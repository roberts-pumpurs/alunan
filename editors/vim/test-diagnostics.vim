" ALUNAN=/absolute/path/to/alunan vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-diagnostics.vim
set encoding=utf-8
source editors/vim/diagnostics.vim
if $ALUNAN !~# '^/' || !executable($ALUNAN)
  echoerr 'Set ALUNAN to the absolute path of the compiler'
  cquit
endif
let s:dir = tempname() . ' saved #é'
call mkdir(s:dir)
let $HOME = s:dir
unlet! $ALUNAN_DIR_READ_SearchRoot
let g:alunan_compiler = s:dir . '/check'
call writefile(['#!/bin/sh', '"$ALUNAN" "$@" > "$HOME/report"', 'status=$?',
      \ 'cat "$HOME/report"', 'exit "$status"'], g:alunan_compiler)
call setfperm(g:alunan_compiler, 'rwx------')

function! s:Wait(condition, description) abort
  let start = reltime()
  while !a:condition()
    if reltimefloat(reltime(start)) > 120
      throw 'Timed out waiting for ' . a:description
    endif
    sleep 50m
  endwhile
endfunction

function! s:Marks() abort
  let props = prop_list(1, {'end_lnum': -1, 'types': ['AlunanError']})
  return map(props, {_, p -> [p.lnum, p.col, p.length]})
endfunction

function! s:Check(package, file, original) abort
  let g:alunan_root = s:dir . '/' . a:package
  execute 'edit ' . fnameescape(g:alunan_root . '/src/' . a:file)
  let line = search('\V' . a:original)
  if !line
    throw 'Missing source line in ' . a:file
  endif
  let original = getline(line)
  let broken = '    let x = "é🌕"; let i = badToken;'
  setlocal fileformat=dos
  call setline(line, broken)
  write
  call ch_logfile(s:dir . '/channel', 'w')
  AlunanDiagnostics
  if a:package ==# 'issue-api'
    call setline(line, original)
    setlocal nomodified
    call s:Wait({-> join(readfile(s:dir . '/channel')) =~# 'textDocument/publishDiagnostics.*badToken'},
          \ 'the stale reply')
    call assert_equal([], s:Marks())
    call assert_equal([], getloclist(0))
    call setline(line, broken)
    write
  endif
  call s:Wait({-> !empty(getloclist(0))}, a:package . ' error')
  call assert_equal([[line, 31, 8]], s:Marks())
  let item = getloclist(0)[0]
  call assert_equal([bufnr(), line, 31], [item.bufnr, item.lnum, item.col])
  call assert_match('badToken', item.text)
  call setline(line, original)
  doautocmd TextChanged
  call assert_equal([], s:Marks())
  call assert_equal([], getloclist(0))
  call delete(s:dir . '/report')
  write
  call s:Wait({-> getfsize(s:dir . '/report') > 0}, a:package . ' check after repair')
  call assert_equal([], s:Marks())
  call assert_equal([], getloclist(0))
  let job = job_info()[0]
  AlunanDiagnostics!
  call s:Wait({-> job_status(job) ==# 'dead'}, 'server shutdown')
  call assert_equal(0, job_info(job).exitval)
  call ch_logfile('')
  let report = json_decode(join(readfile(s:dir . '/report')))
  call assert_equal([], report.diagnostics)
  call assert_equal([], filter(readfile(s:dir . '/channel'), 'v:val =~# "window/showMessage"'))
endfunction

try
  call system('cp -R examples/issue-api examples/search examples/search-filters ' . shellescape(s:dir))
  call assert_equal(0, v:shell_error)
  call s:Check('issue-api', 'routes.alu', 'let n = ifMatch.len();')
  call s:Check('search', 'main.alu', 'let i = args.index;')
catch
  call add(v:errors, v:throwpoint . ' ' . v:exception)
finally
  call ch_logfile('')
  call delete(s:dir, 'rf')
endtry
if !empty(v:errors)
  for error in v:errors
    echom error
  endfor
  cquit
endif
quit!
