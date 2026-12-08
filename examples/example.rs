fn main() {
  let group = minirehs::Group::build(
    ["admin", "token=\\w+", "(?i)password"],
    minirehs::Options::new(),
  )
  .expect("compile group");

  let data = "user admin sees token=abc123 and Password=hunter2";
  println!("patterns: {}", group.len());
  println!("any hit:  {}", group.match_any(data));
  for m in group.find(data) {
    println!(
      "pattern[{}] {:?} at {:?}: {:?}",
      m.pattern,
      m.pattern_str(&group),
      m.from,
      m.value(data)
    );
  }
}
