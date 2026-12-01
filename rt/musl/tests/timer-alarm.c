/* Timers deliver a signal asynchronously and are refused by name (`unreachable`) until the route in
 * docs/design/runtime.md ("Files, clock and entropy at the musl boundary") is built. */
#include <unistd.h>
int main(void) { return (int)alarm(1); }
