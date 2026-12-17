" Run from the repository root with alunan on PATH.
source editors/vim/alunan.vim
function! s:Marks() abort
  let props = prop_list(1, {'end_lnum': -1, 'types': ['AlunanSuspend']})
  return map(props, {_, p -> [p.lnum, p.col, p.length]})
endfunction

let file = tempname() . ' callback.alu'
try
  call writefile([
        \ 'fn apply<E>(cb: fn() needs E) -> Unit needs E { cb()?; }',
        \ 'fn wait() -> Unit needs Suspend {}',
        \ 'fn quiet() -> Unit {}',
        \ 'fn run() -> Unit needs Suspend { apply(quiet); apply(wait); }'], file)
  execute 'edit ' . fnameescape(file)
  AlunanSuspension
  let group = prop_type_get('AlunanSuspend').highlight
  call assert_equal('1', synIDattr(synIDtrans(hlID(group)), 'underline', 'cterm'))
  call assert_equal([[4, 48, 11]], s:Marks())
  call setline(2, 'fn wait() -> Unit {}')
  doautocmd TextChanged
  call assert_equal([], s:Marks())
  write
  call assert_equal([], s:Marks())
  call setline(2, 'fn wait() -> Unit needs Suspend {}')
  write
  doautocmd TextChanged
  call assert_equal([[4, 48, 11]], s:Marks())
  call setline(3, 'fn quiet() -> Unit { wait(); }')
  write
  call assert_equal([], s:Marks())
  edit tests/programs/lending-cursor.alu
  call assert_equal([], s:Marks())
  AlunanSuspension
  call assert_equal([[53, 5, 7]], s:Marks())
finally
  call delete(file)
endtry
if !empty(v:errors)
  for error in v:errors
    echom error
  endfor
  cquit
endif
quit!
