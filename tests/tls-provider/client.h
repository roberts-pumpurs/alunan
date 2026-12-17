#include <openssl/ssl.h>

typedef struct {
    SSL *ssl;
    BIO *wire;
    enum { HANDSHAKE, REQUEST, RESPONSE, SHUTDOWN } phase;
    size_t offered;
    unsigned char response[128];
    size_t received;
} Client;

int start(Client *c, const unsigned char *root, long length, time_t now);
const char *step(Client *c);
int end_input(Client *c);
void release(Client *c);
