// The little of ONNX Runtime the app needs: run one float matrix through one model, get one number.
#ifndef ALENA_ONNX_H
#define ALENA_ONNX_H

#include <stdint.h>

typedef struct alena_onnx alena_onnx;

// NULL when the model cannot be loaded.
alena_onnx *alena_onnx_open(const char *path);
// `features` holds bins * frames values as [1, bins, frames]. Returns 0 and sets `out` on success.
int alena_onnx_run(alena_onnx *session, const float *features, int64_t bins, int64_t frames, float *out);
void alena_onnx_close(alena_onnx *session);

#endif
