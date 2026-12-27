use std::collections::BTreeMap;
fn main(){
 let b=std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
 let a=gm8exe::reader::from_exe(b,None::<fn(&str)>,false,true).map_err(|e|format!("{e}")).unwrap();
 let mb=|n:usize| n as f64/1048576.0;
 let mut px=0;let mut col=0;let mut fr=0;let mut top=vec![];
 for s in a.sprites.iter().flatten(){let p:usize=s.frames.iter().map(|f|f.data.len()).sum();px+=p;fr+=s.frames.len();col+=s.colliders.iter().map(|c|c.data.len()).sum::<usize>();top.push((p,s.frames.len(),String::from_utf8_lossy(&s.name.0).into_owned()));}
 println!("sprites {} frames {} rgba {:.1}MB colliders {:.1}MB",top.len(),fr,mb(px),mb(col));
 let mut bg=0;let mut nb=0;
 for s in a.backgrounds.iter().flatten(){let p=s.data.as_ref().map_or(0,|d|d.len());bg+=p;nb+=1;top.push((p,1,format!("bg:{}",String::from_utf8_lossy(&s.name.0))));}
 println!("backgrounds {nb} rgba {:.1}MB",mb(bg));
 top.sort();top.reverse();for t in top.iter().take(15){println!("  {:.2}MB x{} {}",mb(t.0),t.1,t.2)}
 println!("sounds {} {:.1}MB",a.sounds.iter().flatten().count(),mb(a.sounds.iter().flatten().map(|s|s.data.as_ref().map_or(0,|d|d.len())).sum()));
 println!("included {:.1}MB",mb(a.included_files.iter().map(|i|i.embedded_data.as_ref().map_or(0,|d|d.len())).sum()));
 println!("scripts {} {:.1}MB src; objects {}; rooms {}; ext {}",a.scripts.iter().flatten().count(),mb(a.scripts.iter().flatten().map(|s|s.source.0.len()).sum()),a.objects.iter().flatten().count(),a.rooms.iter().flatten().count(),a.extensions.len());
 let mut sz:BTreeMap<(u32,u32,u32),usize>=BTreeMap::new();for r in a.rooms.iter().flatten(){*sz.entry((r.width,r.height,r.speed)).or_default()+=1;}
 let mut v:Vec<_>=sz.into_iter().collect();v.sort_by_key(|x|std::cmp::Reverse(x.1));println!("rooms w,h,speed: {:?}",&v[..v.len().min(12)]);
 let st=std::fs::read_to_string("/proc/self/status").unwrap();for l in st.lines().filter(|l|l.starts_with("VmHWM")||l.starts_with("VmRSS")){println!("{l}")}
}
