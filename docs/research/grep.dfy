// Model of matches in examples/grep.alu on a 64-bit target.
const MaxIndex: int := 0xffff_ffff_ffff_ffff

ghost predicate OccursAt(line: seq<bv8>, pattern: seq<bv8>, start: int)
{
  0 <= start && start + |pattern| <= |line| &&
  forall j :: 0 <= j < |pattern| ==> line[start + j] == pattern[j]
}

ghost predicate Contains(line: seq<bv8>, pattern: seq<bv8>)
{
  exists start :: OccursAt(line, pattern, start)
}

method Matches(line: seq<bv8>, pattern: seq<bv8>) returns (found: bool)
  requires |line| <= MaxIndex && |pattern| <= MaxIndex
  ensures found == Contains(line, pattern)
{
  if |pattern| > |line| {
    return false;
  }

  assert 0 <= |line| - |pattern| <= MaxIndex;
  var start := 0;
  while start <= |line| - |pattern|
    invariant 0 <= start <= |line|
    invariant forall k :: 0 <= k < start ==> !OccursAt(line, pattern, k)
    decreases |line| - start
  {
    var i := 0;
    while i < |pattern| && line[start + i] == pattern[i]
      invariant 0 <= i <= |pattern|
      invariant forall j :: 0 <= j < i ==> line[start + j] == pattern[j]
      decreases |pattern| - i
    {
      assert i + 1 <= MaxIndex;
      i := i + 1;
    }
    if i == |pattern| {
      assert OccursAt(line, pattern, start);
      return true;
    }
    assert line[start + i] != pattern[i];
    assert !OccursAt(line, pattern, start);
    assert start + 1 <= MaxIndex;
    start := start + 1;
  }
  return false;
}

// The guard in main. Specify the result independently of Contains.
ghost predicate ValidPattern(pattern: seq<bv8>)
{
  0 < |pattern| && forall j :: 0 <= j < |pattern| ==> pattern[j] != 10
}

method CheckPattern(pattern: seq<bv8>) returns (valid: bool)
  requires |pattern| <= MaxIndex
  ensures valid == ValidPattern(pattern)
{
  if |pattern| == 0 {
    return false;
  }
  var newline: seq<bv8> := [10];
  var found := Matches(pattern, newline);
  forall j | 0 <= j < |pattern|
    ensures OccursAt(pattern, newline, j) == (pattern[j] == 10)
  {
    if OccursAt(pattern, newline, j) {
      assert pattern[j + 0] == newline[0];
    }
  }
  return !found;
}

// A caller can pass the original bytes to a stricter API.
type SearchPattern = p: seq<bv8> | ValidPattern(p) ghost witness [97]

datatype PatternCheck = Invalid | Valid(pattern: SearchPattern)

method MainGuard(pattern: seq<bv8>) returns (result: PatternCheck)
  requires |pattern| <= MaxIndex
  ensures result.Valid? == ValidPattern(pattern)
  ensures result.Valid? ==> result.pattern == pattern
{
  var ok := CheckPattern(pattern);
  if !ok {
    return Invalid;
  }
  return Valid(pattern);
}
