define i32 @matches(ptr %line, i64 %n, ptr %pattern, i64 %m) {
entry:
  %too_long = icmp ugt i64 %m, %n
  br i1 %too_long, label %miss, label %init
init:
  %last = sub i64 %n, %m
  br label %outer
outer:
  %start = phi i64 [0, %init], [%next, %advance]
  %fits = icmp ule i64 %start, %last
  br i1 %fits, label %inner, label %miss
inner:
  %i = phi i64 [0, %outer], [%j, %compare]
  %done = icmp eq i64 %i, %m
  br i1 %done, label %hit, label %compare
compare:
  %pos = add i64 %start, %i
  %a = getelementptr i8, ptr %line, i64 %pos
  %b = getelementptr i8, ptr %pattern, i64 %i
  %x = load i8, ptr %a
  %y = load i8, ptr %b
  %equal = icmp eq i8 %x, %y
  %j = add i64 %i, 1
  br i1 %equal, label %inner, label %advance
advance:
  %next = add i64 %start, 1
  br label %outer
hit:
  ret i32 1
miss:
  ret i32 0
}
