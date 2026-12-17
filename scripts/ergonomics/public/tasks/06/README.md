# Fetch a document

Fetch `/` over HTTP/1.1 with GET. Take the server address
`127.0.0.1:port` as the only argument. Include the port in the Host header.

For a 200 response, stream exactly the Content-Length bytes to stdout.
Write each part as it arrives. The server may wait for that output
before sending the rest. Omit the headers and exit 0 as soon as the
body is complete. The server may keep the connection open.

A 302 response has a Location header with an absolute HTTP URL on another
port. Refuse the redirect without connecting to that port. If the server
stalls before sending headers, stop within two seconds. In either case,
exit 2 with empty stdout.

See `examples/session.txt` for a response in two parts.
