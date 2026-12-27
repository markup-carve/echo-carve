use std::env;
use std::fs;

fn main() {
    let path = env::args().nth(1).expect("usage: benchmark <input.crv>");
    let source = fs::read(path).expect("could not read Carve input");
    let mut total = 0;
    for _ in 0..1_000 {
        total += carve::api::render(source.as_slice(), &carve::api::RenderOptions::default())
            .expect("Carve render failed")
            .len();
    }
    println!("{total}");
}
