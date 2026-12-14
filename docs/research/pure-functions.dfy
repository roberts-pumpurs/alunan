module Copy {
  opaque function Min(a: nat, b: nat): (m: nat)
    ensures m <= a && m <= b
    ensures m == a || m == b
  {
    if a <= b then a else b
  }

  method CopyPrefix(src: seq<bv8>, dst: array<bv8>, n: nat)
    requires n <= Min(|src|, dst.Length)
    modifies dst
  {
    forall i | 0 <= i < n {
      dst[i] := src[i];
    }
  }

  method FromBounds(src: seq<bv8>, dst: array<bv8>, n: nat)
    requires n <= |src| && n <= dst.Length
    modifies dst
  {
    CopyPrefix(src, dst, n);
  }

  method FromGuard(src: seq<bv8>, dst: array<bv8>, n: nat)
    modifies dst
  {
    if n <= Min(|src|, dst.Length) {
      CopyPrefix(src, dst, n);
    }
  }
}
