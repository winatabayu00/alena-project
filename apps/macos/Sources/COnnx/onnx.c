#include "alena_onnx.h"

#include <stdlib.h>
#include <string.h>

#include "onnxruntime_c_api.h"

struct alena_onnx {
    const OrtApi *api;
    OrtEnv *env;
    OrtSession *session;
    OrtMemoryInfo *memory;
    char input[64];
    char output[64];
};

// Every status is released; the caller only learns that the step failed.
static int failed(const OrtApi *api, OrtStatus *status) {
    if (status == NULL) return 0;
    api->ReleaseStatus(status);
    return 1;
}

static int name_of(alena_onnx *s, int input, char *out, size_t size) {
    OrtAllocator *allocator = NULL;
    char *name = NULL;
    if (failed(s->api, s->api->GetAllocatorWithDefaultOptions(&allocator))) return 1;
    OrtStatus *status = input ? s->api->SessionGetInputName(s->session, 0, allocator, &name)
                              : s->api->SessionGetOutputName(s->session, 0, allocator, &name);
    if (failed(s->api, status)) return 1;
    int fits = strlen(name) < size;
    if (fits) strcpy(out, name);
    if (failed(s->api, s->api->AllocatorFree(allocator, name))) return 1;
    return !fits;
}

alena_onnx *alena_onnx_open(const char *path) {
    const OrtApi *api = OrtGetApiBase()->GetApi(ORT_API_VERSION);
    if (api == NULL) return NULL;
    alena_onnx *s = calloc(1, sizeof(*s));
    if (s == NULL) return NULL;
    s->api = api;
    OrtSessionOptions *options = NULL;
    int bad = failed(api, api->CreateEnv(ORT_LOGGING_LEVEL_ERROR, "alena", &s->env)) ||
              failed(api, api->CreateSessionOptions(&options)) ||
              failed(api, api->SetIntraOpNumThreads(options, 1)) ||
              failed(api, api->CreateSession(s->env, path, options, &s->session)) ||
              failed(api, api->CreateCpuMemoryInfo(OrtArenaAllocator, OrtMemTypeDefault, &s->memory)) ||
              name_of(s, 1, s->input, sizeof(s->input)) ||
              name_of(s, 0, s->output, sizeof(s->output));
    if (options != NULL) api->ReleaseSessionOptions(options);
    if (bad) {
        alena_onnx_close(s);
        return NULL;
    }
    return s;
}

int alena_onnx_run(alena_onnx *s, const float *features, int64_t bins, int64_t frames, float *out) {
    const int64_t shape[3] = {1, bins, frames};
    OrtValue *input = NULL;
    OrtValue *output = NULL;
    const char *inputs[1] = {s->input};
    const char *outputs[1] = {s->output};
    float *result = NULL;
    int bad = failed(s->api, s->api->CreateTensorWithDataAsOrtValue(
                  s->memory, (void *)features, (size_t)(bins * frames) * sizeof(float), shape, 3,
                  ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &input)) ||
              failed(s->api, s->api->Run(s->session, NULL, inputs, (const OrtValue *const *)&input, 1,
                                         outputs, 1, &output)) ||
              failed(s->api, s->api->GetTensorMutableData(output, (void **)&result));
    if (!bad) *out = result[0];
    if (input != NULL) s->api->ReleaseValue(input);
    if (output != NULL) s->api->ReleaseValue(output);
    return bad;
}

void alena_onnx_close(alena_onnx *s) {
    if (s == NULL) return;
    if (s->memory != NULL) s->api->ReleaseMemoryInfo(s->memory);
    if (s->session != NULL) s->api->ReleaseSession(s->session);
    if (s->env != NULL) s->api->ReleaseEnv(s->env);
    free(s);
}
