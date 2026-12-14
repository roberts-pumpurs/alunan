module Guard {
  // The same executable predicate defines the type and checks dynamic input.
  opaque function ValidPattern(p: seq<bv8>): bool
  {
    |p| > 0 && forall i :: 0 <= i < |p| ==> p[i] != 10
  }

  type SearchPattern = p: seq<bv8> | ValidPattern(p) witness *
  datatype Checked = Invalid | Valid(pattern: SearchPattern)

  method Check(raw: seq<bv8>) returns (result: Checked)
  {
    if !ValidPattern(raw) {
      return Invalid;
    }
    return Valid(raw);
  }
}
