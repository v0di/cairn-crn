/* Test adapter for the PHC Argon2 reference library. Inputs are public. */
#include <argon2.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int decode(const char *hex, uint8_t *bytes, size_t size) {
    static const char digits[] = "0123456789abcdef";
    if (strlen(hex) != size * 2) return 0;
    for (size_t i = 0; i < size; ++i) {
        const char *hi = strchr(digits, hex[2 * i]);
        const char *lo = strchr(digits, hex[2 * i + 1]);
        if (!hi || !lo) return 0;
        bytes[i] = (uint8_t)(((hi - digits) << 4) | (lo - digits));
    }
    return 1;
}

int main(int argc, char **argv) {
    uint8_t password[64], salt[32], tag[64];
    if (argc != 3 || !decode(argv[1], password, sizeof(password)) ||
        !decode(argv[2], salt, sizeof(salt))) return 2;
    int result = argon2_hash(2, 65536, 1, password, sizeof(password), salt,
                            sizeof(salt), tag, sizeof(tag), NULL, 0, Argon2_d,
                            ARGON2_VERSION_13);
    if (result != ARGON2_OK) return 3;
    for (size_t i = 0; i < sizeof(tag); ++i) printf("%02x", (unsigned)tag[i]);
    puts("");
    return 0;
}
