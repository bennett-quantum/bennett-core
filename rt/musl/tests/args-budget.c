/* Relinking with other arguments changes only the arguments' data: main prints the budget it receives. */
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv)
{
    printf("budget %lu\n", argc > 1 ? strtoul(argv[1], NULL, 10) : 0ul);
    return 0;
}
