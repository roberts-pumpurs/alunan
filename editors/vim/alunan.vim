highlight default AlunanSuspend term=underline cterm=underline gui=underline
if empty(prop_type_get('AlunanSuspend'))
  call prop_type_add('AlunanSuspend', {'highlight': 'AlunanSuspend'})
endif

function! s:Clear() abort
  call prop_remove({'type': 'AlunanSuspend', 'all': 1})
endfunction

function! s:Refresh() abort
  call s:Clear()
  if &modified || !filereadable(expand('%:p'))
    return
  endif
  let file = shellescape(expand('%:p'))
  let output = system('alunan check --suspension-sites ' . file . ' 2>/dev/null')
  if v:shell_error
    echohl WarningMsg
    echom 'Suspension marks cleared. Run alunan check for diagnostics.'
    echohl None
    return
  endif
  let report = json_decode(output)
  if report.version != 1
    throw 'Unsupported Alunan suspension report'
  endif
  call prop_add_list({'type': 'AlunanSuspend'}, report.calls)
  let b:alunan_checked_tick = b:changedtick
endfunction

function! s:Enable() abort
  augroup AlunanSuspension
    autocmd! * <buffer>
    autocmd BufReadPost,BufWritePost <buffer> call s:Refresh()
    autocmd TextChanged,TextChangedI,TextChangedP <buffer>
          \ if b:changedtick != get(b:, 'alunan_checked_tick', -1) | call s:Clear() | endif
  augroup END
  call s:Refresh()
endfunction

command! AlunanSuspension call s:Enable()
