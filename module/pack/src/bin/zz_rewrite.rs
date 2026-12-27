fn main() {
    let a: Vec<String> = std::env::args().collect();
    gen6_core::set_workspace(std::path::PathBuf::from(&a[1]));
    let dump = gen6_core::Dump::open(&a[2]).unwrap();
    gen6_core::game::Game::set_current(dump.game());
    let sd = gen6_core::SdCard::open(&a[3]).unwrap();
    let mut library = gen6_pack::Library::open(&sd).unwrap();
    if let Some(file) = a.get(4) { let pack = gen6_pack::Pack::open(std::path::Path::new(file)).unwrap(); println!("installed {:?}", library.install(pack)); println!("saved {:?}", library.save(&sd)); }
    println!("written {:?}", library.apply(&sd, &dump));
}
