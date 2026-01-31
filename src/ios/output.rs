use std::{
    fs::File,
    io::{self, BufWriter, Error, Seek, Write},
    os::raw::{c_long, c_short},
};

pub struct RandomAccessOutputStream<T: Write + Seek> {
    raf: BufWriter<T>,
    marked_pos: Option<u64>,
    current_bit: u64,
    little_endian: bool,
    dirty_byte: Option<u8>,
}

impl RandomAccessOutputStream<File> {
    pub fn new(file: String) -> io::Result<Self> {
        let fp = File::create_new(file)?;
        let raf = BufWriter::new(fp);
        Ok(Self {
            raf,
            marked_pos: None,
            current_bit: 0,
            little_endian: false,
            dirty_byte: None,
        })
    }
}

impl<T: Write + Seek> RandomAccessOutputStream<T> {
    pub fn seek_rel(&mut self, offset: i64) -> io::Result<()> {
        self.raf.seek_relative(offset)
    }

    pub fn seek_abs(&mut self, pos: u64) -> io::Result<u64> {
        self.raf.seek(io::SeekFrom::Start(pos))
    }

    pub fn get_file_pointer(&mut self) -> io::Result<u64> {
        self.raf.stream_position()
    }

    pub fn length(&mut self) -> io::Result<u64> {
        self.mark()?;
        self.raf.seek(io::SeekFrom::End(0))?;
        let l = self.get_file_pointer()?;
        self.reset()?;
        Ok(l)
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

    pub fn order(&mut self, little_endian: bool) {
        self.little_endian = little_endian;
    }

    pub fn is_little_endian(&self) -> bool {
        self.little_endian
    }

    pub fn write_line(&mut self, s: String) -> io::Result<usize> {
        self.raf.write((s + "\n").as_bytes())
    }

    pub fn write_bits(&mut self, value: u64, n_bits: u64) -> io::Result<()> {
        if n_bits == 0 {
            return Ok(());
        }

        let mut n_to_write = n_bits;
        let mut bit_stream = value;

        // use bitstream to complete dirty byte as much as possible
        if let Some(dirty_byte) = self.dirty_byte {
            let n_to_fill_byte = 8 - self.current_bit;
            let n_lead_zeros = self.current_bit;

            // Not enough to complete dirty byte, update dirty byte and finish
            if n_to_write < n_to_fill_byte {
                let n_trail_zeros = n_to_fill_byte - n_to_write;
                let mut bits = (bit_stream & 0xff) as u8;

                bits = bits << n_lead_zeros >> n_lead_zeros;
                bits = bits >> n_trail_zeros << n_trail_zeros;

                return Ok(self.dirty_byte = Some(dirty_byte | bits));
            }
            //
            // We can complete dirty byte and flush (write) it
            else {
                let mut bits = (bit_stream & 0xff) as u8;

                bits = bits << n_lead_zeros >> n_lead_zeros;

                self.dirty_byte = Some(dirty_byte | bits);
                self.flush()?;

                n_to_write -= n_to_fill_byte;
                bit_stream >>= n_to_fill_byte
            }
        }

        // then extract as many full bytes as posssible
        for _ in 0..n_to_write / 8 {
            let byte = (bit_stream & 0xff) as u8;
            self.write_byte(byte)?;
            bit_stream >>= 8;
        }

        // then write left over bits into new dirty byte if required
        if n_to_write > 0 {
            bit_stream <<= 8 - n_to_write;
            self.dirty_byte = Some((bit_stream & 0xff) as u8)
        }

        Ok(())
    }

    // i.e. self.write_bitstring("001010010")
    pub fn write_bit_string(&mut self, bit_str: String) -> io::Result<()> {
        for c in bit_str.chars() {
            match c {
                '0' => self.write_bits(0, 1)?,
                '1' => self.write_bits(1, 1)?,
                bad => return Err(Error::other(format!("Bad char {bad}"))),
            }
        }
        Ok(())
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.flush()?;
        self.raf.write(bytes).map(|_| {})
    }

    pub fn write_bytes_exact(&mut self, bytes: &[u8], offset: u64, len: u64) -> io::Result<()> {
        let old_mark = self.marked_pos;
        let bytes = bytes
            .iter()
            .take(len as usize)
            .map(|a| a.to_owned())
            .collect::<Vec<u8>>();

        self.mark()?;
        self.seek_abs(offset)?;
        self.flush()?;
        self.write_bytes(&bytes)?;
        self.reset()?;
        self.marked_pos = old_mark;

        Ok(())
    }

    pub fn write_boolean(&mut self, b: bool) -> io::Result<()> {
        self.write_byte(b as u8)
    }

    pub fn write_char(&mut self, b: char) -> io::Result<()> {
        self.write_byte(b as u8)
    }

    pub fn write_float(&mut self, b: f32) -> io::Result<()> {
        let bytes = if self.is_little_endian() {
            b.to_le_bytes()
        } else {
            b.to_be_bytes()
        };
        self.write_bytes(&bytes)
    }

    pub fn write_double(&mut self, b: f64) -> io::Result<()> {
        let bytes = if self.is_little_endian() {
            b.to_le_bytes()
        } else {
            b.to_be_bytes()
        };
        self.write_bytes(&bytes)
    }

    pub fn write_i32(&mut self, b: i32) -> io::Result<()> {
        let bytes = if self.is_little_endian() {
            b.to_le_bytes()
        } else {
            b.to_be_bytes()
        };
        self.write_bytes(&bytes)
    }

    pub fn write_long(&mut self, b: c_long) -> io::Result<()> {
        let bytes = if self.is_little_endian() {
            b.to_le_bytes()
        } else {
            b.to_be_bytes()
        };
        self.write_bytes(&bytes)
    }

    pub fn write_short(&mut self, b: c_short) -> io::Result<()> {
        let bytes = if self.is_little_endian() {
            b.to_le_bytes()
        } else {
            b.to_be_bytes()
        };
        self.write_bytes(&bytes)
    }

    pub fn write_byte(&mut self, byte: u8) -> io::Result<()> {
        self.flush()?;
        self.raf.write(&[byte]).map(|_| {})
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

    pub fn flush(&mut self) -> io::Result<()> {
        if let Some(b) = self.dirty_byte {
            self.raf.write(&[b])?;
            self.dirty_byte = None;
        }
        Ok(())
    }
}
