#ifndef CAIRN_BRIDGE_H
#define CAIRN_BRIDGE_H
#include <stddef.h>
#include <stdint.h>

/* Nonempty input ranges must be readable for the duration of these synchronous calls. */
int64_t cairn_mobile_open(const uint8_t *path, size_t path_len,
                          const uint8_t *network, size_t network_len);
void cairn_mobile_close(int64_t handle);
/* Returns owned UTF-8 JSON, or NULL. The caller must release it once using cairn_mobile_free. */
char *cairn_mobile_request(int64_t handle, const uint8_t *command, size_t command_len,
                           const uint8_t *secret, size_t secret_len);
void cairn_mobile_free(char *value);
#endif
