//! Memory probe: compiles every script and reports what the code tree costs in RAM.
use crate::gml::{runtime::{Instruction, Node}, Compiler};

fn rss() -> usize {
    std::fs::read_to_string("/proc/self/statm").ok()
        .and_then(|s| s.split(' ').nth(1).and_then(|x| x.parse::<usize>().ok())).unwrap_or(0) * 4
}

pub fn run(path: &str) {
    let mut assets = gm8exe::reader::from_exe(std::fs::read(path).unwrap(), None::<fn(&str)>, false, false)
        .map_err(|e| e.to_string()).unwrap();
    assets.sprites.clear();
    assets.backgrounds.clear();
    assets.sounds.clear();
    println!("sizeof Node {} Instruction {} Value {}", std::mem::size_of::<Node>(),
        std::mem::size_of::<Instruction>(), std::mem::size_of::<crate::gml::Value>());
    let mut c = Compiler::new();
    for (i, s) in assets.scripts.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s))) {
        c.register_script(s.name.0.clone(), i);
    }
    #[cfg(target_env = "gnu")]
    unsafe { libc::malloc_trim(0) };
    let before = rss();
    let start = std::time::Instant::now();
    use crate::asset::script::{Script, ScriptCache};
    let source: usize = assets.scripts.iter().flatten().map(|s| s.source.0.len()).sum();
    let scripts: Vec<_> = std::mem::take(&mut assets.scripts).into_iter()
        .map(|s| s.map(|s| Box::new(Script::new(s.name.into(), &s.source.0)))).collect();
    unsafe { libc::malloc_trim(0) };
    println!("packed scripts in {:?}, rss {} KB", start.elapsed(), rss());
    let mut cache = ScriptCache::default();
    let (mut out, mut errors, mut peak, mut slowest) = (Vec::new(), 0, 0, Vec::new());
    for id in 0..scripts.len() {
        let t = std::time::Instant::now();
        match cache.get(&scripts, id, &mut c) { Ok(Some(_)) => out.push(id), Ok(None) => (), Err(_) => errors += 1 }
        slowest.push((t.elapsed(), id));
        if id % 16 == 0 { peak = peak.max(rss()); }
    }
    slowest.sort();
    slowest.reverse();
    println!("peak rss {} KB; slowest compiles {:?}", peak, slowest.iter().take(5).map(|(t, i)|
        (t.as_millis(), scripts[*i].as_ref().unwrap().name.decode_utf8().into_owned())).collect::<Vec<_>>());
    let took = start.elapsed();
    #[cfg(target_env = "gnu")]
    unsafe { libc::malloc_trim(0) };
    println!("rss {} -> {} KB; {} scripts, {} errors, {} KB source, {:?}", before, rss(), out.len(), errors, source / 1024, took);
}
