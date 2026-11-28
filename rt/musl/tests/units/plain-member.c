/* A function test.py compiles with plain clang into an archive member of a copied library directory, alone and merged
 * with checked-seed.c, to check that link.py refuses a member with a function without bennett-cc's mark. */
int plain_member(void) { return 7; }
