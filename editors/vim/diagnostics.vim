if exists('s:client')
  finish
endif
let s:bridge = expand('<sfile>:p:h:h') . '/diagnostics.py'
let s:client = {}

highlight default AlunanError term=underline cterm=underline gui=undercurl guisp=Red
if empty(prop_type_get('AlunanError'))
  call prop_type_add('AlunanError', {'highlight': 'AlunanError'})
endif

function! s:Uri(path) abort
  return 'file://' . substitute(uri_encode(a:path), '%2F', '/', 'g')
endfunction

function! s:BufferText(buf) abort
  let eol = getbufvar(a:buf, '&fileformat') ==# 'dos' ? "\r\n" : "\n"
  let lines = getbufline(a:buf, 1, '$')
  if getbufvar(a:buf, '&endofline') && (a:buf != bufnr() || line2byte(line('$') + 1) > 0)
    call add(lines, '')
  endif
  return join(lines, eol)
endfunction

function! s:Position(pos) abort
  let line = a:pos.line + 1
  let text = getbufline(s:client.buf, line)
  if empty(text)
    let last = getbufinfo(s:client.buf)[0].linecount
    return [last, strlen(getbufline(s:client.buf, last)[0]) + 1]
  endif
  return [line, byteidxcomp(text[0], a:pos.character, 1) + 1]
endfunction

function! s:Display(diagnostics) abort
  let c = s:client
  call prop_remove({'bufnr': c.buf, 'type': 'AlunanError', 'all': 1})
  let items = []
  for d in a:diagnostics
    let [line, col] = s:Position(d.range.start)
    let [end_line, end_col] = s:Position(d.range.end)
    call prop_add(line, col, {'bufnr': c.buf, 'type': 'AlunanError',
          \ 'end_lnum': end_line, 'end_col': end_col})
    let message = d.message
    for info in get(d, 'relatedInformation', [])
      let start = info.location.range.start
      let message .= printf(' | %s:%d:%d (UTF-16) %s', uri_decode(info.location.uri),
            \ start.line + 1, start.character + 1, info.message)
    endfor
    call add(items, {'bufnr': c.buf, 'lnum': line, 'col': col, 'type': 'E', 'text': message})
  endfor
  call setloclist(c.win, [], 'r', {'id': c.list, 'items': items})
endfunction

function! s:Receive(channel, msg) abort
  let c = s:client
  if empty(c) || a:channel isnot job_getchannel(c.job)
        \ || getbufvar(c.buf, 'changedtick') != c.version || getbufvar(c.buf, '&modified')
    return
  endif
  if a:msg.method ==# 'textDocument/publishDiagnostics'
    let p = a:msg.params
    if p.uri ==# c.uri && p.version == c.version
      call s:Display(p.diagnostics)
    endif
  elseif a:msg.method ==# 'window/showMessage'
    echohl WarningMsg
    echomsg a:msg.params.message
    echohl None
  endif
endfunction

function! s:Change(save) abort
  let c = s:client
  if !a:save && c.version == b:changedtick
    return
  endif
  call s:Display([])
  let text = s:BufferText(bufnr())
  if c.version != b:changedtick
    let c.version = b:changedtick
    call ch_sendexpr(c.job, {'method': 'textDocument/didChange', 'params': {
          \ 'textDocument': {'uri': c.uri, 'version': c.version},
          \ 'contentChanges': [{'text': text}]}})
  endif
  if a:save
    call ch_sendexpr(c.job, {'method': 'textDocument/didSave', 'params': {
          \ 'textDocument': {'uri': c.uri}, 'text': text}})
  endif
endfunction

function! s:Stop() abort
  if empty(s:client)
    return
  endif
  autocmd! AlunanDiagnostics
  call s:Display([])
  let c = s:client
  let s:client = {}
  if job_status(c.job) ==# 'run'
    call ch_sendexpr(c.job, {'method': 'textDocument/didClose',
          \ 'params': {'textDocument': {'uri': c.uri}}})
    call ch_sendexpr(c.job, {'method': 'shutdown', 'params': v:null},
          \ {'callback': {ch, reply -> ch_sendexpr(ch, {'method': 'exit'})}})
  endif
endfunction

function! s:Exited(job, status) abort
  if !empty(s:client) && a:job is s:client.job
    call s:Stop()
    echoerr 'Alunan diagnostics server exited with status ' . a:status
  endif
endfunction

function! s:Start() abort
  let compiler = get(g:, 'alunan_compiler', '')
  let root = get(g:, 'alunan_root', '')
  if compiler !~# '^/' || !executable(compiler) || root !~# '^/' || !isdirectory(root)
    throw 'Set g:alunan_compiler and g:alunan_root to absolute paths for the compiler and trusted package'
  endif
  let root = resolve(root)->trim('/', 2)
  let path = resolve(expand('%:p'))
  if &modified || path !~# '\.alu$' || !filereadable(path) || stridx(path, root . '/') != 0
    throw 'Open a saved .alu file in the trusted package'
  endif
  let watch = get(g:, 'alunan_watch', [])
  if type(watch) != v:t_list
    throw 'Set g:alunan_watch to a list of absolute .alu file paths'
  endif
  for file in watch
    if type(file) != v:t_string || file !~# '^/.*\.alu$' || !filereadable(file)
      throw 'Expected an absolute path to a readable .alu file in g:alunan_watch'
    endif
  endfor
  call s:Stop()
  let job = job_start(['python3', '-I', s:bridge, compiler, root] + watch,
        \ {'in_mode': 'lsp', 'out_mode': 'lsp', 'out_cb': function('s:Receive'),
        \ 'exit_cb': function('s:Exited')})
  let caps = {'general': {'positionEncodings': ['utf-16']}, 'textDocument': {
        \ 'publishDiagnostics': {'relatedInformation': v:true, 'versionSupport': v:true}}}
  let response = ch_evalexpr(job, {'method': 'initialize', 'params': {
        \ 'processId': getpid(), 'rootUri': s:Uri(root), 'capabilities': caps}}, {'timeout': 5000})
  if !has_key(response, 'result')
    call job_stop(job)
    throw 'Alunan diagnostics initialization failed: ' . string(get(response, 'error', 'no reply'))
  endif
  call setloclist(0, [], ' ', {'title': 'Alunan'})
  let s:client = {'job': job, 'buf': bufnr(), 'win': win_getid(), 'list': getloclist(0, {'id': 0}).id,
        \ 'uri': s:Uri(path), 'version': b:changedtick}
  augroup AlunanDiagnostics
    autocmd TextChanged,TextChangedI,TextChangedP <buffer> call s:Change(0)
    autocmd BufWritePost <buffer> call s:Change(1)
    autocmd BufWinLeave,BufFilePre,BufReadPre,VimLeavePre <buffer> call s:Stop()
  augroup END
  call ch_sendexpr(job, {'method': 'initialized', 'params': {}})
  call ch_sendexpr(job, {'method': 'textDocument/didOpen', 'params': {'textDocument': {
        \ 'uri': s:client.uri, 'version': s:client.version, 'languageId': 'alunan', 'text': s:BufferText(bufnr())}}})
endfunction

command! -bang AlunanDiagnostics if <bang>0 | call s:Stop() | else | call s:Start() | endif

function! s:Current(channel, version) abort
  let c = s:client
  let path = resolve(expand('%:p'))
  return !empty(c) && job_getchannel(c.job) is a:channel
        \ && c.buf == bufnr() && c.win == win_getid() && !&modified
        \ && c.version == a:version && b:changedtick == a:version
        \ && c.uri ==# s:Uri(path) && filereadable(path)
        \ && s:BufferText(bufnr()) ==# join(readfile(path, 'b'), "\n")
endfunction

function! s:Document() abort
  if empty(s:client) || !s:Current(job_getchannel(s:client.job), b:changedtick)
    throw 'Save the current file and run :AlunanDiagnostics first'
  endif
  return {'uri': s:client.uri, 'version': b:changedtick}
endfunction

function! s:Jump(version, origin, channel, reply) abort
  if !s:Current(a:channel, a:version) || getpos('.') != a:origin
    return
  endif
  if has_key(a:reply, 'error')
    echomsg a:reply.error.message
    return
  endif
  let target = a:reply.result
  if target is v:null
    echomsg 'No imported function at the cursor'
    return
  endif
  let path = uri_decode(strpart(target.uri, strlen('file://')))
  if !filereadable(path) || sha256(join(readfile(path, 'b'), "\n")) !=# target.sha256
    echomsg 'The saved definition changed'
    return
  endif
  let buf = bufadd(path)
  call bufload(buf)
  if getbufvar(buf, '&modified') || sha256(s:BufferText(buf)) !=# target.sha256
    echomsg 'The definition buffer differs from the saved file'
    return
  endif
  let start = target.range.start
  normal! m'
  execute 'buffer ' . buf
  call cursor(start.line + 1, byteidxcomp(getline(start.line + 1), start.character, 1) + 1)
endfunction

function! s:Definition() abort
  let params = {'textDocument': s:Document(), 'position': {
        \ 'line': line('.') - 1, 'character': utf16idx(getline('.'), col('.') - 1, 1)}}
  call ch_sendexpr(s:client.job, {'method': 'textDocument/definition', 'params': params},
        \ {'callback': function('s:Jump', [b:changedtick, getpos('.')])})
endfunction

function! s:Imports(lead, line, pos) abort
  let module = matchstr(a:lead, '^.*\ze::\w*$')
  if empty(module)
    return []
  endif
  let doc = s:Document()
  let channel = job_getchannel(s:client.job)
  let reply = ch_evalexpr(channel, {'method': 'alunan/exports',
        \ 'params': {'textDocument': doc, 'module': module}}, {'timeout': 120000})
  if !s:Current(channel, doc.version)
    return []
  endif
  if !has_key(reply, 'result')
    throw get(get(reply, 'error', {}), 'message', 'Alunan exports timed out')
  endif
  let names = map(reply.result, {_, name -> module . '::' . name})
  return filter(names, {_, name -> stridx(name, a:lead) == 0})
endfunction

function! s:Import(name) abort
  call s:Document()
  if a:name !~# '^\%(\h\w*::\)\+\h\w*$'
    throw 'Expected module::name'
  endif
  call append(0, 'use ' . a:name . ';')
endfunction

command! AlunanDefinition call s:Definition()
command! -nargs=1 -complete=customlist,<SID>Imports AlunanImport call s:Import(<q-args>)
