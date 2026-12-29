//! Native health probe for a signed fixture release. The build identity is appended at publication.
use std::io::{Read, Seek, SeekFrom};
fn main() {
    assert_eq!(std::env::args().nth(1).as_deref(), Some("--version"));
    let mut file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
    file.seek(SeekFrom::End(-32)).unwrap();
    let mut tail = [0; 32];
    file.read_exact(&mut tail).unwrap();
    let start = tail.iter().rposition(|&b| b == 0).unwrap() + 1;
    println!("{}", std::str::from_utf8(&tail[start..]).unwrap());
}
