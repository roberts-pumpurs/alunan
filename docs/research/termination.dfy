module Stream {
  method ScanChunk(n: nat) {
    var end := 0;
    while end < n {
      end := end + 1;
    }
  }

  method CountDown(n: nat) {
    if n > 0 {
      CountDown(n - 1);
    }
  }

  method Read() returns (n: nat)
    ensures n <= 8192
  {
    n := 1;
  }

  method Search()
    decreases *
  {
    while true
      decreases *
    {
      var n := Read();
      if n == 0 { break; }
      ScanChunk(n);
    }
  }

  method Run()
    decreases *
  {
    Search();
  }
}
