//! Desktop tool: turns the game's `.exe` into the `.pak` the Miyoo build loads.
#![allow(dead_code)]

#[path = "../../gm8emulator/src/pack.rs"]
mod pack;
#[path = "../../gm8emulator/src/media.rs"]
mod media;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.len() == 4 && args[1] == "media" {
        match media::create(args[2].as_ref(), args[3].as_ref()) {
            Ok(n) => return println!("{} files packed and checked", n),
            Err(e) => {
                eprintln!("{}", e);
                std::process::exit(1);
            },
        }
    }
    if args.len() != 3 {
        eprintln!("usage: packer GAME.exe OUT.pak | packer media GAME_DIR OUT.pak");
        std::process::exit(2);
    }
    if let Err(e) = pack::convert(args[1].as_ref(), args[2].as_ref()) {
        eprintln!("{}", e);
        std::process::exit(1);
    }
}
