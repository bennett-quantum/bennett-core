/* A function test.py compiles with bennett-cc and merges with plain-member.c into one archive member, to check that
 * link.py refuses a member whose functions are not all marked. */
int checked_seed(void) { return 1; }
