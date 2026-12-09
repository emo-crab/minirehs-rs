//! The mvs machine codec: encodes/decodes the compiled machine state into the
//! opaque machine blob the `.rehs` image carries, and rebuilds a plan from it.
//!
//! The blob holds everything a load recovers from the image: each pattern's
//! optional Glushkov bit-parallel NFA, its normalized required literals, and
//! its text anchors. It intentionally holds no regex-matcher or prefilter
//! state — those are rebuilt at load (the matcher is a dependency black box,
//! the Aho-Corasick prefilter is rebuilt cheaply from the literals).

use std::sync::Arc;

use minirehs_per_pattern::{Plan as PerPatternPlan, Reader, Writer};

use crate::nfa::Nfa;
use crate::pattern::Pattern;
use crate::plan::{MvsPlan, build_prefilter, prefix_flags};

/// Encodes `patterns` into the machine blob.
pub fn encode(patterns: &[Pattern]) -> Vec<u8> {
  let mut w = Writer::new();
  for pattern in patterns {
    write_pattern(&mut w, pattern);
  }
  w.into_inner()
}

/// Decodes the machine blob back into compiled pattern states.
///
/// Returns `None` when the blob is truncated or malformed (a corrupt image).
pub fn decode(buf: &[u8]) -> Option<Vec<Pattern>> {
  let mut r = Reader::new(buf);
  let mut out = Vec::new();
  loop {
    if r.remaining() == 0 {
      break;
    }
    let pat = read_pattern(&mut r)?;
    out.push(pat);
  }
  Some(out)
}

fn write_pattern(w: &mut Writer, pattern: &Pattern) {
  w.u8(if pattern.nfa.is_some() { 1 } else { 0 });
  if let Some(nfa) = &pattern.nfa {
    write_nfa(w, nfa);
  }
  w.u32(pattern.literals.len() as u32);
  for lit in &pattern.literals {
    w.bytes_len(lit);
  }
  w.u8(pattern.anchors.0 as u8);
  w.u8(pattern.anchors.1 as u8);
}

fn read_pattern(r: &mut Reader) -> Option<Pattern> {
  let has_nfa = r.u8()?;
  let nfa = if has_nfa == 1 {
    Some(read_nfa(r)?)
  } else {
    None
  };
  let n_literals = r.u32()? as usize;
  let mut literals = Vec::with_capacity(n_literals);
  for _ in 0..n_literals {
    literals.push(r.bytes()?.to_vec());
  }
  let anchor_start = r.u8()? != 0;
  let anchor_end = r.u8()? != 0;
  Some(Pattern {
    nfa,
    literals,
    anchors: (anchor_start, anchor_end),
  })
}

fn write_nfa(w: &mut Writer, nfa: &Nfa) {
  w.u32(nfa.nword as u32);
  write_words(w, &nfa.first);
  write_words(w, &nfa.last_any);
  write_words(w, &nfa.last_end);
  w.u32(nfa.follow.len() as u32);
  for row in &nfa.follow {
    write_words(w, row);
  }
  w.u32(nfa.cuts.len() as u32);
  for &cut in &nfa.cuts {
    w.u32(cut);
  }
  for &sym in &nfa.ascii_sym {
    w.u32(sym);
  }
  w.u32(nfa.reach.len() as u32);
  for row in &nfa.reach {
    write_words(w, row);
  }
  w.u8(nfa.anchored_start as u8);
  w.u8(nfa.require_end as u8);
}

fn read_nfa(r: &mut Reader) -> Option<Nfa> {
  let nword = r.u32()? as usize;
  let first = read_words(r, nword)?;
  let last_any = read_words(r, nword)?;
  let last_end = read_words(r, nword)?;
  let n_follow = r.u32()? as usize;
  let mut follow = Vec::with_capacity(n_follow);
  for _ in 0..n_follow {
    follow.push(read_words(r, nword)?);
  }
  let n_cuts = r.u32()? as usize;
  let mut cuts = Vec::with_capacity(n_cuts);
  for _ in 0..n_cuts {
    cuts.push(r.u32()?);
  }
  let mut ascii_sym = [0u32; 128];
  for slot in ascii_sym.iter_mut() {
    *slot = r.u32()?;
  }
  let n_reach = r.u32()? as usize;
  let mut reach = Vec::with_capacity(n_reach);
  for _ in 0..n_reach {
    reach.push(read_words(r, nword)?);
  }
  let anchored_start = r.u8()? != 0;
  let require_end = r.u8()? != 0;
  Some(Nfa {
    nword,
    first,
    last_any,
    last_end,
    follow,
    cuts,
    ascii_sym,
    reach,
    anchored_start,
    require_end,
  })
}

fn write_words(w: &mut Writer, words: &[u64]) {
  for &word in words {
    w.u64(word);
  }
}

fn read_words(r: &mut Reader, n: usize) -> Option<Vec<u64>> {
  let mut out = Vec::with_capacity(n);
  for _ in 0..n {
    out.push(r.u64()?);
  }
  Some(out)
}

/// Rebuilds an mvs plan from an image machine blob and its expressions.
///
/// The expensive pure-Rust analysis (the Glushkov NFA, literal extraction and
/// anchoring) comes from the blob; only the shared regex matcher and the
/// Aho-Corasick prefilter are rebuilt (the matcher is a dependency black box,
/// the prefilter is cheap to rebuild from the literals). Returns `Err` with a
/// message when the blob is truncated/malformed or the matcher cannot be
/// rebuilt.
pub fn load_machines(
  patterns: &[String],
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  report_location: bool,
  machines: &[u8],
) -> Result<Arc<MvsPlan>, String> {
  let compiled = decode(machines).ok_or_else(|| {
    "machine blob does not decode to a valid mvs plan (truncated or malformed)".to_owned()
  })?;
  if compiled.len() != patterns.len() {
    return Err(format!(
      "machine blob holds {} patterns, expected {}",
      compiled.len(),
      patterns.len()
    ));
  }
  let prefixed: Vec<String> = patterns
    .iter()
    .map(|p| prefix_flags(p, case_insensitive, dot_all, multiline))
    .collect();
  let per_pattern = PerPatternPlan::compile(&prefixed, !report_location).map_err(|err| {
    format!(
      "pattern {}: failed to rebuild regex matcher: {}",
      err.pattern_index(),
      err.message()
    )
  })?;
  let (ac, lit_to_patterns, always_on) = build_prefilter(&compiled);
  let anchors = compiled.iter().map(|pat| pat.anchors).collect();
  Ok(Arc::new(MvsPlan {
    per_pattern,
    anchors,
    patterns: compiled,
    ac,
    always_on,
    lit_to_patterns,
    case_insensitive,
    report_location,
  }))
}
