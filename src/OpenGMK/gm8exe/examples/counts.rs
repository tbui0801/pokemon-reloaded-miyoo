// Counts the parts of the game that become many small structures in memory.
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 let r:Vec<_>=a.rooms.iter().flatten().collect();
 println!("tiles {} (max room {}), instances {}, with code {}, views {}, bgs {}",r.iter().map(|r|r.tiles.len()).sum::<usize>(),r.iter().map(|r|r.tiles.len()).max().unwrap(),r.iter().map(|r|r.instances.len()).sum::<usize>(),r.iter().flat_map(|r|&r.instances).filter(|i|!i.creation_code.0.is_empty()).count(),r.iter().map(|r|r.views.len()).sum::<usize>(),r.iter().map(|r|r.backgrounds.len()).sum::<usize>());
 println!("instance code {} KB, room code {} KB",r.iter().flat_map(|r|&r.instances).map(|i|i.creation_code.0.len()).sum::<usize>()/1024,r.iter().map(|r|r.creation_code.0.len()).sum::<usize>()/1024);
 println!("tile struct {} B",std::mem::size_of::<gm8exe::asset::room::Tile>());
 println!("fonts {} dmap+pix {} KB",a.fonts.iter().flatten().count(),a.fonts.iter().flatten().map(|f|f.pixel_map.len()).sum::<usize>()/1024);
 println!("constants {}, triggers {}, timelines {}, paths {} points {}",a.constants.len(),a.triggers.iter().flatten().count(),a.timelines.iter().flatten().count(),a.paths.iter().flatten().count(),a.paths.iter().flatten().map(|p|p.points.len()).sum::<usize>());
 println!("per-frame colliders sprites {}",a.sprites.iter().flatten().filter(|s|s.per_frame_colliders).count());
 let find=|n:&str|a.scripts.iter().flatten().find(|s|&*s.name.0==n.as_bytes()).map(|s|String::from_utf8_lossy(&s.source.0).into_owned());
 for n in std::env::args().skip(2){println!("--- {n}\n{}",find(&n).unwrap_or_default())}
}
