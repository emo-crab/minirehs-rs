// Member 的历史调试探针，保持原始写法；`#[rustfmt::skip]` 使其不纳入格式检查。
#[rustfmt::skip]
fn main() {
    // regex crate ground truth: does `.` match arbitrary bytes?
    let re = regex::bytes::Regex::new("a.c").unwrap();
    println!("regex a.c on acb={:?} axb={:?} abc={:?}", re.find(b"acb"), re.find(b"axb"), re.find(b"abc"));
    let re = regex::bytes::Regex::new("a.b").unwrap();
    println!("regex a.b on acb={:?} axb={:?} abc={:?}", re.find(b"acb"), re.find(b"axb"), re.find(b"abc"));
    // minirehs per_pattern with (?s) inline
    let g = minirehs::Group::build(["(?s)a.c"], minirehs::Options::new().with_backend(minirehs::Backend::PerPattern)).unwrap();
    println!("pp inline-s a.c on acb={:?}", g.find("acb"));
    let g = minirehs::Group::build(["a.c"], minirehs::Options::new().dot_all(true).with_backend(minirehs::Backend::PerPattern)).unwrap();
    println!("pp dotall opt a.c on acb={:?}", g.find("acb"));
}
