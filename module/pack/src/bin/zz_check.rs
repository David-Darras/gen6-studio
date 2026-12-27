// <model folder>
fn main() { let d = std::env::args().nth(1).unwrap(); let raw = std::fs::read(format!("{d}/0.raw")).unwrap(); let (mut n, mut bad, mut largest) = (0, 0, 0);
 for s in 0..(raw.len() - 4) / 4 { let at = 4 + 4 * s; let (first, count) = (u16::from_le_bytes([raw[at], raw[at + 1]]) as usize, raw[at + 2] as usize); if count == 0 { continue }
  for k in 0..count { let f: Vec<Option<Vec<u8>>> = (0..8).map(|i| std::fs::read(format!("{d}/{}.pc", 4 + 8 * (first + k) + i)).ok().map(|b| { assert_eq!(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize, b.len() - 4); b[4..].to_vec() })).collect();
   if f.iter().all(Option::is_none) { continue } n += 1; let mut say = |m: String| { bad += 1; println!("species {} model {k} (file {}): {m}", s + 1, 4 + 8 * (first + k)) };
   if f.iter().any(Option::is_none) { say("a file is missing".into()); continue }
   let f: Vec<Vec<u8>> = f.into_iter().flatten().collect(); let size = f[0].len() + f[1].len() + f[2].len().max(f[3].len()) + f[5].len().max(f[6].len()) + f[7].len(); largest = largest.max(size); if size > 2_800_000 { say(format!("{size} bytes")) }
   if !matches!(gen6_modelport::repair::looks(&f[0]), Ok(None)) { say("repairs still change it".into()) }
   let part = |i: usize| gen6_modelport::pc::entries(&f[i]).unwrap()[0].to_vec(); if gen6_core::model::parse_model(&part(0)).is_err() { say("model".into()) } if gen6_core::model::parse_textures(&part(2)).is_err() { say("textures".into()) }
   if gen6_core::motion::MotionPack::parse(&part(5)).and_then(|m| m.motion(0).map(|_| ()).map_err(|e| e.into())).is_err() { say("motions".into()) } } }
 println!("{n} models, {bad} faults, largest {largest}"); }
