" ALUNAN=/absolute/path/to/alunan vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-watch.vim
set encoding=utf-8
source editors/vim/diagnostics.vim
if $ALUNAN !~# '^/' || !executable($ALUNAN)
  echoerr 'Set ALUNAN to the absolute path of the compiler'
  cquit
endif
let s:dir = tempname() . ' watch #é'
call mkdir(s:dir)
let $HOME = s:dir
let g:alunan_compiler = s:dir . '/check'
let g:alunan_root = s:dir . '/issue-api/tests/caller'
let s:routes = s:dir . '/issue-api/src/routes.alu'
let g:alunan_watch = [s:routes]

function! s:Wait(condition, description, timeout) abort
  let start = reltime()
  while !a:condition()
    if reltimefloat(reltime(start)) > a:timeout
      throw 'Timed out waiting for ' . a:description
    endif
    sleep 50m
  endwhile
endfunction

function! s:Published() abort
  return len(filter(readfile(s:dir . '/channel'), 'v:val =~# "textDocument/publishDiagnostics"'))
endfunction

function! s:Check(status, description) abort
  call s:Wait({-> filereadable(s:dir . '/started')}, a:description . ' to start', 5)
  call s:Wait({-> filereadable(s:dir . '/result')}, a:description . ' to finish', 120)
  let [status, before] = split(readfile(s:dir . '/result')[0])
  call assert_equal(a:status, str2nr(status), a:description)
  call s:Wait({-> s:Published() > str2nr(before)}, a:description . ' diagnostics', 5)
  call delete(s:dir . '/started')
  call delete(s:dir . '/result')
endfunction

function! s:Replace(lines) abort
  call writefile(a:lines, s:routes . '.tmp')
  if rename(s:routes . '.tmp', s:routes)
    throw 'Could not replace routes.alu'
  endif
endfunction

function! s:Marks() abort
  let props = prop_list(1, {'end_lnum': -1, 'types': ['AlunanError']})
  return map(props, {_, p -> [p.lnum, p.col, p.length]})
endfunction

try
  call system('cp -R examples/issue-api ' . shellescape(s:dir))
  call assert_equal(0, v:shell_error)
  " Only count replies that arrive after the real compiler finishes.
  call writefile(['#!/bin/sh', 'touch "$HOME/started"', '"$ALUNAN" "$@"', 'status=$?',
        \ 'echo "$status $(grep -c textDocument/publishDiagnostics "$HOME/channel")" > "$HOME/tmp"',
        \ 'mv "$HOME/tmp" "$HOME/result"', 'exit "$status"'], g:alunan_compiler)
  call setfperm(g:alunan_compiler, 'rwx------')
  let s:original = readfile(s:routes)
  let s:broken = map(copy(s:original), {_, line -> substitute(line,
        \ '^pub fn decode(', 'pub fn decode(extra: Int, ', '')})
  call assert_notequal(s:original, s:broken)
  execute 'edit ' . fnameescape(g:alunan_root . '/src/lib.alu')
  let s:version = b:changedtick
  let s:caller = readfile(expand('%:p'), 'b')
  call ch_logfile(s:dir . '/channel', 'w')
  AlunanDiagnostics
  call s:Check(0, 'initial check')
  call assert_equal([], s:Marks())
  call assert_equal([], getloclist(0))

  call s:Replace(s:broken)
  call s:Check(1, 'check after changing decode')
  call assert_equal([[11, 23, 49]], s:Marks())
  let [s:item] = getloclist(0)
  call assert_equal([bufnr(), 11, 23, 'E'], [s:item.bufnr, s:item.lnum, s:item.col, s:item.type])
  call assert_match('decode expects 6 arguments, got 5', s:item.text)

  call s:Replace(s:original)
  call s:Check(0, 'check after restoring decode')
  call assert_equal([], s:Marks())
  call assert_equal([], getloclist(0))
  call assert_equal(s:version, b:changedtick)
  call assert_equal(s:caller, readfile(expand('%:p'), 'b'))
  let s:job = job_info()[0]
  AlunanDiagnostics!
  call s:Wait({-> job_status(s:job) ==# 'dead'}, 'server shutdown', 5)
  call assert_equal(0, job_info(s:job).exitval)
  call assert_equal([], filter(readfile(s:dir . '/channel'),
        \ 'v:val =~# "window/showMessage\\|textDocument/didChange\\|textDocument/didSave"'))
catch
  call add(v:errors, v:throwpoint . ' ' . v:exception)
finally
  AlunanDiagnostics!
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
