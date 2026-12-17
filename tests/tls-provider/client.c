#include "client.h"
#include <openssl/err.h>
#include <openssl/x509v3.h>

#define HOST "fetch.test"
static const char request[] = "GET / HTTP/1.1\r\nHost: " HOST "\r\n\r\n";

int start(Client *c, const unsigned char *root, long length, time_t now) {
    if (!OPENSSL_init_ssl(OPENSSL_INIT_NO_LOAD_CONFIG, NULL) || !length || now < 0)
        return 0;

    const unsigned char *p = root;
    X509 *ca = d2i_X509(NULL, &p, length);
    SSL_CTX *ctx = SSL_CTX_new(TLS_client_method());
    if (ca && p == root + length && ctx &&
        X509_STORE_add_cert(SSL_CTX_get_cert_store(ctx), ca) &&
        SSL_CTX_set_min_proto_version(ctx, TLS1_3_VERSION) &&
        SSL_CTX_set_max_proto_version(ctx, TLS1_3_VERSION)) {
        SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, NULL);
        c->ssl = SSL_new(ctx);
    }
    X509_free(ca);
    SSL_CTX_free(ctx);
    if (!c->ssl || !SSL_set1_host(c->ssl, HOST) ||
        !SSL_set_tlsext_host_name(c->ssl, HOST))
        return 0;
    SSL_clear_options(c->ssl, SSL_OP_ENABLE_MIDDLEBOX_COMPAT);
    SSL_set_hostflags(c->ssl, X509_CHECK_FLAG_NEVER_CHECK_SUBJECT |
                              X509_CHECK_FLAG_NO_WILDCARDS);
    X509_VERIFY_PARAM_set_time(SSL_get0_param(c->ssl), now);

    BIO *tls;
    if (!BIO_new_bio_pair(&tls, 64, &c->wire, 64))
        return 0;
    SSL_set_bio(c->ssl, tls, tls);
    return 1;
}

const char *step(Client *c) {
    SSL *ssl = c->ssl;
    int n;
    ERR_clear_error();
    switch (c->phase) {
    case HANDSHAKE:
        n = SSL_connect(ssl);
        if (n == 1) {
            if (SSL_version(ssl) != TLS1_3_VERSION || SSL_session_reused(ssl) ||
                !SSL_get0_peer_certificate(ssl) || SSL_get_verify_result(ssl) != X509_V_OK)
                return "unauthenticated";
            c->phase = REQUEST;
            return "drain";
        }
        break;
    case REQUEST:
        c->offered = sizeof(request) - 1;
        n = SSL_write(ssl, request, c->offered);
        if (n > 0) {
            if ((size_t)n != c->offered)
                return "short request";
            c->phase = RESPONSE;
            return "drain";
        }
        break;
    case RESPONSE:
        if (c->received == sizeof(c->response))
            return "response too large";
        n = SSL_read(ssl, c->response + c->received, sizeof(c->response) - c->received);
        if (n > 0) {
            c->received += n;
            return "again";
        }
        break;
    case SHUTDOWN:
        n = SSL_shutdown(ssl);
        if (n == 1)
            return "closed";
        if (n == 0)
            return "drain";
        break;
    default:
        return "invalid phase";
    }

    switch (SSL_get_error(ssl, n)) {
    case SSL_ERROR_WANT_READ:
        return "read";
    case SSL_ERROR_WANT_WRITE:
        return "drain";
    case SSL_ERROR_ZERO_RETURN:
        if (c->phase == RESPONSE) {
            c->phase = SHUTDOWN;
            return "again";
        }
        return "early close";
    case SSL_ERROR_SSL:
        if (ERR_GET_REASON(ERR_peek_last_error()) == SSL_R_UNEXPECTED_EOF_WHILE_READING)
            return "truncated";
        switch (SSL_get_verify_result(ssl)) {
        case X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT_LOCALLY: return "issuer";
        case X509_V_ERR_HOSTNAME_MISMATCH: return "name";
        case X509_V_ERR_CERT_NOT_YET_VALID: return "not yet valid";
        case X509_V_ERR_CERT_HAS_EXPIRED: return "expired";
        }
    }
    return "protocol error";
}

int end_input(Client *c) {
    return BIO_shutdown_wr(c->wire);
}

void release(Client *c) {
    BIO_free(c->wire);
    SSL_free(c->ssl);
}
