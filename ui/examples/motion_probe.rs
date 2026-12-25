//! Try the moving-cover lookup on a computer: motion_probe "<artist>" "<album>"
fn main() {
    let a: Vec<String> = std::env::args().collect();
    println!("{}", saranpod_ui::motion::prefetch(&a[1], &a[2]));
}
