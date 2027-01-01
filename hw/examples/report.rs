//! Write a problem report from the command line (over SSH): `report <version>`.
fn main() {
    match saranpod_hw::report::make(&std::env::args().nth(1).unwrap_or_default(), "") {
        Ok(p) => println!("{p}"),
        Err(e) => eprintln!("{e}"),
    }
}
