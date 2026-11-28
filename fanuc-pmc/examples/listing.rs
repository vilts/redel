//! Print the decoded mnemonic listing of a ROM image.
//!
//! `cargo run -p fanuc-pmc --example listing -- <rom file> [first net] [last net]`

use fanuc_pmc::{container, header::Header, ladder};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let path = args
        .get(1)
        .ok_or("usage: listing <rom file> [first net] [last net]")?;
    let first: u32 = args.get(2).map_or(Ok(1), |s| s.parse())?;
    let last: u32 = args.get(3).map_or(Ok(u32::MAX), |s| s.parse())?;

    let image = container::load(&std::fs::read(path)?)?;
    let header = Header::parse(&image.data)?;
    let program = ladder::decode(&image.data, &header)?;
    for net in program
        .nets
        .iter()
        .filter(|n| (first..=last).contains(&n.number))
    {
        println!("N{:05}", net.number);
        for i in &net.instructions {
            println!(
                "  {:5}  {:#06x}  {}",
                i.step,
                i.offset,
                ladder::mnemonic(&i.op, &ladder::RB2_TABLES)
            );
        }
    }
    Ok(())
}
