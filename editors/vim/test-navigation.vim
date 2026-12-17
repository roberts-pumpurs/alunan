" ALUNAN=/absolute/path/to/alunan vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-navigation.vim
set encoding=utf-8 wildchar=<Tab>
source editors/vim/diagnostics.vim
let g:alunan_compiler = $ALUNAN
let s:dir = tempname() . ' saved #é'
call mkdir(s:dir)
let $HOME = s:dir
unlet! $ALUNAN_DIR_READ_SearchRoot

function! s:Wait(condition, description) abort
  let start = reltime()
  while !a:condition()
    if reltimefloat(reltime(start)) > 120
      throw 'Timed out waiting for ' . a:description
    endif
    sleep 50m
  endwhile
endfunction

function! s:Imports() abort
  let g:alunan_root = s:dir . '/search'
  execute 'edit ' . fnameescape(g:alunan_root . '/src/flags.alu')
  AlunanDiagnostics
  call assert_equal(['search_filters::Decision', 'search_filters::Glob',
        \ 'search_filters::applyIgnore', 'search_filters::glob', 'search_filters::supportedGlob'],
        \ getcompletion('AlunanImport search_filters::', 'cmdline'))
  call feedkeys(":AlunanImport search_filters::gl\<Tab>\<CR>", 'xt')
  call assert_equal('use search_filters::glob;', getline(1))
  call assert_true(&modified)
  AlunanDiagnostics!
  bwipeout!
endfunction

function! s:Definition() abort
  let g:alunan_root = s:dir . '/issue-api/tests/caller'
  let target = s:dir . '/issue-api/src/routes.alu'
  execute 'edit ' . fnameescape(g:alunan_root . '/src/lib.alu')
  1substitute/, decode,/, decode as decodeRoute,/
  let lnum = search('let route = match decode(')
  substitute/let route = match decode(/let label = "é🌊"; let route = match decodeRoute(/
  setlocal fileformat=dos
  write
  call cursor(lnum, match(getline(lnum), 'decodeRoute(') + 1)
  let origin = bufnr()
  call ch_logfile(s:dir . '/channel', 'w')
  AlunanDiagnostics
  AlunanDefinition
  let original = getline(lnum)
  call setline(lnum, original . ' ')
  call setline(lnum, original)
  setlocal nomodified
  call s:Wait({-> join(readfile(s:dir . '/channel')) =~# 'sha256'}, 'late definition')
  call assert_equal(origin, bufnr())
  write
  let dep = bufadd(target)
  call bufload(dep)
  call setbufline(dep, 1, 'stale dependency')
  call setbufvar(dep, '&modified', 0)
  AlunanDefinition
  call s:Wait({-> execute('messages') =~# 'definition buffer differs'}, 'changed destination')
  call assert_equal(origin, bufnr())
  execute 'bwipeout! ' . dep
  AlunanDefinition
  call s:Wait({-> bufnr() != origin}, 'renamed call across a dependency')
  call assert_equal(resolve(target), resolve(expand('%:p')))
  call assert_match('^pub fn decode(', getline('.'))
  call assert_equal(8, col('.'))
endfunction

try
  call system('cp -R examples/issue-api examples/search examples/search-filters examples/file-reader examples/byte-fields ' . shellescape(s:dir))
  call assert_equal(0, v:shell_error)
  call s:Imports()
  call s:Definition()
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
