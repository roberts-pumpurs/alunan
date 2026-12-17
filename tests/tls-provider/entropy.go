//go:build entropy

package probe

/*
extern int refuse, allowed, denied;
void watch_client(int active);
int seed_primary(void);
int reseed_failed(void);
*/
import "C"

func seedPrimary() bool        { return C.seed_primary() == 1 }
func refuseEntropy()           { C.refuse = 1 }
func entropyCalls() (int, int) { return int(C.allowed), int(C.denied) }
func reseedFailed() bool       { return C.reseed_failed() == 1 }

func watchClient()  { C.watch_client(1) }
func stopWatching() { C.watch_client(0) }
