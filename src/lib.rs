pub mod ios;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_works() {
        let _ = ios::input::RandomAccessInputStream::from_file("assets/test.txt".into()).unwrap();
        let _ = ios::output::RandomAccessOutputStream::new("assets/output.txt".into());
    }
}
