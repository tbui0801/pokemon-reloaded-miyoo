// Lists which keyboard keys the game's code checks, and how often.
use std::collections::BTreeMap;
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 let mut m:BTreeMap<String,(usize,String)>=BTreeMap::new();
 let mut scan=|src:&[u8],who:&str|{let s=String::from_utf8_lossy(src).into_owned();for (i,_) in s.match_indices("keyboard_check"){let t:String=s[i..].chars().take(70).collect();if let (Some(o),Some(c))=(t.find('('),t.find(')')){if c>o{let k=if t[o..].starts_with("(ord("){t[o+1..].split(')').next().unwrap().to_string()}else{t[o+1..c].to_string()};let e=m.entry(k).or_insert((0,String::new()));e.0+=1;if e.1.len()<150&&!e.1.contains(who){e.1.push(' ');e.1.push_str(who)}}}}};
 for s in a.scripts.iter().flatten(){scan(&s.source.0,&String::from_utf8_lossy(&s.name.0))}
 for o in a.objects.iter().flatten(){let n=String::from_utf8_lossy(&o.name.0).into_owned();for ev in &o.events{for (_,acts) in ev{for ac in acts{scan(&ac.fn_code.0,&n);for p in ac.param_strings.iter(){scan(&p.0,&n)}}}}}
 for o in a.objects.iter().flatten(){for (t,ev) in o.events.iter().enumerate(){if t==5||t==9||t==10{for (k,_) in ev{let e=m.entry(format!("event{t}:{k}")).or_insert((0,String::new()));e.0+=1;if e.1.len()<100{e.1.push(' ');e.1.push_str(&String::from_utf8_lossy(&o.name.0))}}}}}
 for (k,(n,w)) in m{println!("{n:5} {k}  ::{w}")}
}
