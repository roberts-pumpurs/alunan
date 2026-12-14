(set-logic QF_LIA)
(declare-const src Int)
(declare-const dst Int)
(declare-const n Int)
(declare-const m Int)
(assert (and (>= src 0) (>= dst 0) (>= n 0) (>= m 0)))

(define-fun fits () Bool (and (<= n src) (<= n dst)))
(define-fun allowed () Bool (<= n m))
(assert (and (<= m src) (<= m dst)))

; Can an allowed copy exceed either buffer?
(push)
(assert (and allowed (not fits)))
(check-sat)
(pop)

; Can the weak contract exclude a copy that fits both?
(push)
(assert (and fits (not allowed)))
(assert (and (= src 8) (= dst 3) (= n 3) (= m 0)))
(check-sat)
(get-value (src dst n m))
(pop)

; Can either direction fail if the result must equal one argument?
(assert (or (= m src) (= m dst)))
(assert (distinct fits allowed))
(check-sat)
