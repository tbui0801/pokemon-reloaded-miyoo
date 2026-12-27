// list <exe> <word>...: script and object names containing any of the words.
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 let w:Vec<String>=std::env::args().skip(2).map(|s|s.to_lowercase()).collect();
 for (i,s) in a.scripts.iter().enumerate(){if let Some(s)=s{let n=String::from_utf8_lossy(&s.name.0).into_owned();if w.iter().any(|w|n.to_lowercase().contains(w)){println!("script {i} {n} {}",s.source.0.len())}}}
 for (i,s) in a.objects.iter().enumerate(){if let Some(s)=s{let n=String::from_utf8_lossy(&s.name.0).into_owned();if w.iter().any(|w|n.to_lowercase().contains(w)){println!("object {i} {n}")}}}
}
