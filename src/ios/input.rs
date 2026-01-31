use std::io::{BufReader, Error, Read, Seek, SeekFrom};
use std::{fs::File, io};

const MAX_BUFF_SIZE: u64 = 1024;

pub struct RandomAccessInputStream<T: Read + Seek> {
    raf: BufReader<T>,
    length: u64,
    full_length: u64,
    little_endian: bool,
    buff_n_bytes: u64,
    current_bit: u64,
    marked_pos: Option<u64>,
}

impl RandomAccessInputStream<File> {
    pub fn from_file(file: String) -> io::Result<Self> {
        let fp = File::open(file)?;
        let full_length = fp.metadata()?.len();
        let raf = BufReader::new(fp);

        Ok(Self {
            raf,
            length: full_length,
            full_length: full_length,
            little_endian: false,
            buff_n_bytes: 1,
            current_bit: 0,
            marked_pos: None,
        })
    }
}

pub struct ByteArray {
    cursor_pos: u64,
    buff: Vec<u8>,
}

impl ByteArray {
    pub fn new(buff: Vec<u8>) -> Self {
        Self {
            cursor_pos: 0,
            buff,
        }
    }
}

impl io::Read for ByteArray {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let limit = std::cmp::min(self.buff.len() - self.cursor_pos as usize, buf.len());
        for i in 0..limit {
            buf[i] = self.buff[self.cursor_pos as usize + i];
            self.cursor_pos += 1;
        }
        Ok(limit)
    }
}

fn clamp(v: i64, b: (i64, i64)) -> i64 {
    std::cmp::max(b.0, std::cmp::min(b.1, v))
}

impl io::Seek for ByteArray {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match pos {
            SeekFrom::Current(p) => {
                self.cursor_pos =
                    clamp(self.cursor_pos as i64 + p, (0, self.buff.len() as i64)) as u64;
                Ok(self.cursor_pos)
            }
            SeekFrom::End(p) => {
                self.cursor_pos =
                    clamp(self.buff.len() as i64 - p, (0, self.buff.len() as i64)) as u64;
                Ok(self.cursor_pos)
            }
            SeekFrom::Start(p) => {
                self.cursor_pos = clamp(p as i64, (0, self.buff.len() as i64)) as u64;
                Ok(self.cursor_pos)
            }
        }
    }
}

impl RandomAccessInputStream<ByteArray> {
    fn from_byte_array(arr: Vec<u8>) -> Self {
        let full_length = arr.len() as u64;
        let raf = BufReader::new(ByteArray::new(arr));
        Self {
            raf,
            length: full_length,
            full_length: full_length,
            little_endian: false,
            buff_n_bytes: 1,
            current_bit: 0,
            marked_pos: None,
        }
    }
}

impl<T: Read + Seek> RandomAccessInputStream<T> {
    pub fn set_buff_size(&mut self, sz: u64) -> io::Result<()> {
        if sz > 0 && sz < MAX_BUFF_SIZE {
            Ok(self.buff_n_bytes = sz)
        } else {
            Err(Error::other(format!("Invalid Buff Size: {sz}")))
        }
    }

    pub fn seek_rel(&mut self, offset: i64) -> io::Result<()> {
        self.raf.seek_relative(offset)
    }

    pub fn seek_abs(&mut self, pos: u64) -> io::Result<u64> {
        self.raf.seek(SeekFrom::Start(pos))
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn set_length(&mut self, new_length: u64) -> io::Result<()> {
        if new_length <= self.full_length {
            Ok(self.length = new_length)
        } else {
            Err(Error::other(format!("Invalid length: {new_length}")))
        }
    }

    pub fn order(&mut self, little_endian: bool) {
        self.little_endian = little_endian;
    }

    pub fn is_little_endian(&self) -> bool {
        self.little_endian
    }

    pub fn get_file_pointer(&mut self) -> io::Result<u64> {
        self.raf.stream_position()
    }

    fn seek_read(&mut self, ts: &Vec<u8>, buff: &mut Vec<u8>) -> io::Result<Option<usize>> {
        self.raf.read_exact(buff)?;

        match buff.iter().position(|a| ts.contains(a)) {
            None => Ok(None),
            Some(i) => {
                self.seek_rel(i as i64 - self.buff_n_bytes as i64 + 1)?;
                Ok(Some(i + 1))
            }
        }
    }

    pub fn seek_until(&mut self, terminators: Vec<u8>) -> io::Result<()> {
        let mut buff = vec![0x0].repeat(self.buff_n_bytes as usize); // <- cast could fail
        let rem = self.length() - self.get_file_pointer()?;

        let max_reads = rem / self.buff_n_bytes;
        let end_bytes = rem % self.buff_n_bytes;

        for _ in 0..max_reads {
            let s = self.seek_read(&terminators, &mut buff)?;
            if s.is_some() {
                return Ok(());
            }
        }

        let mut buff = vec![0x0].repeat(end_bytes as usize); // <- cast could fail
        let s = self.seek_read(&terminators, &mut buff)?;

        if s.is_some() {
            Ok(())
        } else {
            Err(Error::other(format!("String not found")))
        }
    }

    pub fn seek_read_until(&mut self, terminators: Vec<u8>) -> io::Result<Vec<u8>> {
        let mut buff = vec![0x0].repeat(self.buff_n_bytes as usize); // <- cast could fail
        let rem = self.length() - self.get_file_pointer()?;
        let mut out = vec![];

        let max_reads = rem / self.buff_n_bytes;
        let end_bytes = rem % self.buff_n_bytes;

        for _ in 0..max_reads {
            match self.seek_read(&terminators, &mut buff)? {
                Some(i) => {
                    out = vec![out, buff[0..i].to_vec()].concat();
                    return Ok(out);
                }
                None => {
                    out = vec![out, buff.clone()].concat();
                }
            }
        }

        let mut buff = vec![0x0].repeat(end_bytes as usize); // <- cast could fail
        match self.seek_read(&terminators, &mut buff)? {
            Some(i) => {
                out = vec![out, buff[0..i].to_vec()].concat();
                return Ok(out);
            }
            None => Err(Error::other(format!("String not found"))),
        }
    }

    pub fn skip_bits(&mut self, n_bits: u64) -> io::Result<()> {
        let n_bytes = n_bits / 8;
        let err = Error::other(format!(
            "Integer overflow {} + {}",
            n_bits, self.current_bit
        ));
        self.current_bit = n_bits.checked_add(self.current_bit).ok_or(err)? % 8;
        self.skip_bytes(n_bytes)
    }

    pub fn skip_bytes(&mut self, n_bytes: u64) -> io::Result<()> {
        self.seek_rel(n_bytes as i64).map(|_| {})
    }

    fn peek_byte(&mut self) -> io::Result<u8> {
        let b = self.read_byte()?;
        self.seek_rel(-1)?;
        Ok(b)
    }

    pub fn read_byte(&mut self) -> io::Result<u8> {
        let mut buff = [0x0u8];
        self.raf.read_exact(&mut buff)?;
        Ok(*buff.get(0).unwrap())
    }

    fn read_n_bytes(&mut self, n: usize) -> io::Result<Vec<u8>> {
        let mut buff = vec![0].repeat(n);
        self.raf.read_exact(&mut buff)?;
        Ok(buff)
    }

    pub fn read(&mut self, buff: &mut [u8], offset: u64) -> io::Result<usize> {
        self.seek_abs(offset)?;
        self.raf.read(buff)
    }

    pub fn read_bits(&mut self, n_bits: u64) -> io::Result<i32> {
        let mut out = 0i32;
        let mut remaining_bits = n_bits;

        if n_bits == 0 {
            return Ok(0);
        }

        // start reading within first byte
        if self.current_bit > 0 {
            let bits_to_boundary = 8 - self.current_bit;

            // finish reading before end of first byte
            if remaining_bits < bits_to_boundary {
                let back_mask = 0xff >> self.current_bit;
                let front_mask = 0xff << bits_to_boundary - remaining_bits;
                let cb = self.peek_byte()? & back_mask & front_mask;
                self.current_bit += remaining_bits;
                return Ok(
                    (out << remaining_bits) | (cb >> bits_to_boundary - remaining_bits) as i32
                );
            }
            //
            // read to byte boundary
            else {
                let cb = self.read_byte()? & (0xff >> self.current_bit);
                out = (out << bits_to_boundary) | (cb as i32);
                remaining_bits -= bits_to_boundary;
                self.current_bit = 0;
            }
        }

        while remaining_bits > 0 {
            // finish reading in current byte
            if remaining_bits < 8 {
                let cb = self.peek_byte()? >> (8 - remaining_bits);
                out = (out << remaining_bits) + (cb as i32);
                self.current_bit = remaining_bits;
                remaining_bits = 0;
            }
            //
            // read entire byte
            else {
                let cb = self.read_byte()?;
                out = (out << 8) + (cb as i32);
                remaining_bits -= 8;
            }
        }

        Ok(out)
    }

    pub fn is_bit_on_byte_boundary(&self) -> bool {
        self.current_bit == 0
    }

    pub fn read_bool(&mut self) -> io::Result<bool> {
        Ok(self.read_byte()? != 0u8)
    }

    pub fn read_char(&mut self) -> io::Result<char> {
        let c = self.read_byte()?;
        let err = Error::other(format!("Failed to read byte: {c} as char."));
        char::from_u32(c as u32).ok_or(err)
    }

    pub fn read_double(&mut self) -> io::Result<f64> {
        let arr = self.read_n_bytes(8)?;
        let err = Error::other(format!("Failed to read bytes: {:?} as double.", arr));
        let barr = arr.try_into().map_err(|_| err)?;
        if self.is_little_endian() {
            Ok(f64::from_le_bytes(barr))
        } else {
            Ok(f64::from_be_bytes(barr))
        }
    }

    pub fn read_float(&mut self) -> io::Result<f32> {
        let arr = self.read_n_bytes(4)?;
        let err = Error::other(format!("Failed to read bytes: {:?} as float.", arr));
        let barr = arr.try_into().map_err(|_| err)?;
        if self.is_little_endian() {
            Ok(f32::from_le_bytes(barr))
        } else {
            Ok(f32::from_be_bytes(barr))
        }
    }

    pub fn read_i32(&mut self) -> io::Result<i32> {
        let arr = self.read_n_bytes(4)?;
        let err = Error::other(format!("Failed to read bytes: {:?} as i32.", arr));
        let barr = arr.try_into().map_err(|_| err)?;
        if self.is_little_endian() {
            Ok(i32::from_le_bytes(barr))
        } else {
            Ok(i32::from_be_bytes(barr))
        }
    }

    pub fn read_u32(&mut self) -> io::Result<u32> {
        let arr = self.read_n_bytes(4)?;
        let err = Error::other(format!("Failed to read bytes: {:?} as u32.", arr));
        let barr = arr.try_into().map_err(|_| err)?;
        if self.is_little_endian() {
            Ok(u32::from_le_bytes(barr))
        } else {
            Ok(u32::from_be_bytes(barr))
        }
    }

    pub fn read_u64(&mut self) -> io::Result<u64> {
        let arr = self.read_n_bytes(8)?;
        let err = Error::other(format!("Failed to read bytes: {:?} as u64.", arr));
        let barr = arr.try_into().map_err(|_| err)?;
        if self.is_little_endian() {
            Ok(u64::from_le_bytes(barr))
        } else {
            Ok(u64::from_be_bytes(barr))
        }
    }

    pub fn read_line(&mut self) -> io::Result<String> {
        let arr = self.seek_read_until(vec!['\n' as u8])?;
        String::from_utf8(arr).map_err(|e| Error::other(format!("{}", e)))
    }

    pub fn read_cstring(&mut self) -> io::Result<String> {
        let arr = self.seek_read_until(vec!['\0' as u8])?;
        String::from_utf8(arr).map_err(|e| Error::other(format!("{}", e)))
    }

    pub fn read_string(&mut self, n: usize) -> io::Result<String> {
        let n = std::cmp::min(n, self.available()? as usize);
        let arr = self.read_n_bytes(n)?;
        String::from_utf8(arr).map_err(|e| Error::other(format!("{}", e)))
    }

    pub fn available(&mut self) -> io::Result<u64> {
        Ok(self.length() - self.get_file_pointer()?)
    }

    pub fn read_u16(&mut self) -> io::Result<u16> {
        let arr = self.read_n_bytes(std::mem::size_of::<u16>())?;
        let err = Error::other(format!("Failed to read bytes: {:?} as short.", arr));
        let barr = arr.try_into().map_err(|_| err)?;
        if self.is_little_endian() {
            Ok(u16::from_le_bytes(barr))
        } else {
            Ok(u16::from_be_bytes(barr))
        }
    }

    pub fn mark(&mut self) -> io::Result<()> {
        Ok(self.marked_pos = Some(self.get_file_pointer()?))
    }

    pub fn reset(&mut self) -> io::Result<()> {
        let p = self
            .marked_pos
            .ok_or(Error::other(format!("No marker set!")))?;
        self.seek_abs(p).map(|_| {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correct_length() {
        let input = RandomAccessInputStream::from_file("assets/test.txt".into()).unwrap();
        assert_eq!(input.length(), 132);
    }

    #[test]
    fn seek_until() {
        let mut input = RandomAccessInputStream::from_file("assets/test.txt".into()).unwrap();
        let mut buff = vec![0x0, 0x0];

        input.set_buff_size(10).unwrap();
        input.seek_until(vec![b';', b'.']).unwrap();
        input.raf.read_exact(&mut buff).unwrap();

        assert_eq!(buff, vec![b' ', b'a']);
    }

    #[test]
    fn seek_read_until() {
        let mut input = RandomAccessInputStream::from_file("assets/test.txt".into()).unwrap();

        input.set_buff_size(10).unwrap();
        let s = input.seek_read_until(vec![b';', b'.']).unwrap();

        let out = String::from_utf8(s).unwrap();
        let expected = "this is an example file\nHere is another - line in the example file\nIm adding this line;";

        assert_eq!(out, expected);
    }

    #[test]
    fn read_bits_correctly() {
        let mut input = RandomAccessInputStream::from_file("assets/binary.txt".into()).unwrap();

        let out = input.read_bits(8).unwrap();
        assert_eq!(out, 0b01000001);

        let out = input.read_bits(4).unwrap();
        assert_eq!(out, 0b100);

        let out = input.read_bits(6).unwrap();
        assert_eq!(out, 0b110001);

        let out = input.read_bits(18).unwrap();
        assert_eq!(out, 0b000010010001010101);

        let out = input.read_bits(3).unwrap();
        assert_eq!(out, 0b001);

        let out = input.read_bits(9).unwrap();
        assert_eq!(out, 0b001010100);

        input.seek_abs(0).unwrap();
        let out = input.read_bits(35).unwrap();
        assert_eq!(out, 0b00001010011000100001001000101010);

        // A        L        B        E       R         T
        // 01000001 0100 110001 000010010001010101 001 001010100
        // A - 01000001
        // L - 01001100
        // B - 01000010
        // E = 01000101
        // R - 01010010
        // T - 01010100
    }

    #[test]
    fn read_line_correctly() {
        let mut input = RandomAccessInputStream::from_file("assets/test.txt".into()).unwrap();
        let s = input.read_line().unwrap();
        let expected = "this is an example file\n";

        assert_eq!(s, expected);
    }

    #[test]
    fn set_and_return_to_marker_correctly() {
        let mut input = RandomAccessInputStream::from_file("assets/test.txt".into()).unwrap();

        let s1 = input.read_line().unwrap();
        input.mark().unwrap();

        let s2 = input.read_line().unwrap();
        input.reset().unwrap();

        let s3 = input.read_string(5).unwrap();

        let e1 = "this is an example file\n";
        let e2 = "Here is another - line in the example file\n";
        let e3 = "Here ";

        assert_eq!(s1, e1);
        assert_eq!(s2, e2);
        assert_eq!(s3, e3);
    }
}
