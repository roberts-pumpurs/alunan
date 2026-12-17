#include <stdio.h>
#include <string.h>

int main(int argc, char **argv, char **env) {
  FILE *log = fopen("launches", "a");
  if (!log || fputc('+', log) == EOF || fclose(log))
    return 1;

  if (argc == 2 && (!strcmp(argv[1], "stdout") || !strcmp(argv[1], "stderr"))) {
    for (int i = 0; i < 4096; i++) {
      fputc('o', stdout);
      fputc('e', stderr);
    }
    fputc('!', !strcmp(argv[1], "stdout") ? stdout : stderr);
    return 0;
  }

  for (int i = 0; i < argc; i++)
    fwrite(argv[i], 1, strlen(argv[i]) + 1, stdout);
  for (int i = 0; env[i]; i++)
    fwrite(env[i], 1, strlen(env[i]) + 1, stderr);
  return 37;
}
