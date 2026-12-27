// names <exe> <script id or name>...: looks scripts up both ways.
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 for q in std::env::args().skip(2){for (i,s) in a.scripts.iter().enumerate(){if let Some(s)=s{let n=String::from_utf8_lossy(&s.name.0);if n==q||q==i.to_string(){println!("{q}: {i} {n}")}}}}
}
