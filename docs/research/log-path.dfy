// The Unix scope "*/*.log" in ADR 0029. Model byte contents only.
const Slash: bv8 := 47
const Dot: bv8 := 46
const Suffix: seq<bv8> := [Dot, 108, 111, 103]

ghost predicate Component(s: seq<bv8>)
{
  0 < |s| && s[0] != Dot &&
  forall i :: 0 <= i < |s| ==> s[i] != Slash && s[i] != 0
}

ghost predicate LogPathAt(path: seq<bv8>, split: int)
{
  0 < split < |path| - 5 &&
  path[split] == Slash &&
  Component(path[..split]) &&
  Component(path[split + 1..|path| - 4]) &&
  path[|path| - 4..] == Suffix
}

ghost predicate LogPath(path: seq<bv8>)
{
  exists split :: LogPathAt(path, split)
}

lemma JoinLogPath(dir: seq<bv8>, stem: seq<bv8>)
  requires Component(dir) && Component(stem)
  ensures LogPath(dir + [Slash] + stem + Suffix)
{
  var path := dir + [Slash] + stem + Suffix;
  assert path[..|dir|] == dir;
  assert path[|dir| + 1..|path| - 4] == stem;
  assert path[|path| - 4..] == Suffix;
  assert LogPathAt(path, |dir|);
}
