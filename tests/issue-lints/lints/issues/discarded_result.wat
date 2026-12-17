(module
  (memory (export "memory") 1 1)
  (func (export "lint_v1") (param $count i32)
    (local $p i32)
    (loop $next
      (i32.store8 offset=3 (local.get $p)
        (i32.and
          (i32.eq (i32.load8_u (local.get $p)) (i32.const 2))
          (i32.and
            (i32.eqz (i32.load8_u offset=1 (local.get $p)))
            (i32.eqz (i32.load8_u offset=2 (local.get $p))))))
      (local.set $p (i32.add (local.get $p) (i32.const 4)))
      (br_if $next (i32.lt_u (local.get $p)
        (i32.mul (local.get $count) (i32.const 4)))))))
