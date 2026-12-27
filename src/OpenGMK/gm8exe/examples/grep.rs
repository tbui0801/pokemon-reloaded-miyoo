// grep <exe> <word>...: prints the script lines that contain every word. `=Name` prints a whole script.
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 for pat in std::env::args().skip(2){
  println!("##### {pat}");
  for s in a.scripts.iter().flatten(){let n=String::from_utf8_lossy(&s.name.0).into_owned();let src=String::from_utf8_lossy(&s.source.0).into_owned();
   if let Some(w)=pat.strip_prefix('='){if n==w{println!("{src}")}continue}
   for (i,l) in src.lines().enumerate(){if pat.split('&').all(|p|l.contains(p)){println!("{n}:{}: {}",i+1,l.trim().chars().take(180).collect::<String>())}}}
 }
}
