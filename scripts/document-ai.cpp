// Single-request helper for the bundled Qwen GGUF. Only generated text goes
// to stdout. The prompt arrives on stdin so it never appears in process lists.
#include "llama.h"
#include <iostream>
#include <iterator>
#include <string>
#include <vector>

int main(int argc, char **argv) {
    if (argc != 2) return 1;
    std::string prompt(std::istreambuf_iterator<char>(std::cin), {});
    if (prompt.empty() || prompt.size() > 8192) return 1;

    llama_backend_init();
    auto *model = llama_model_load_from_file(argv[1], llama_model_default_params());
    if (!model) return 2;
    auto *vocab = llama_model_get_vocab(model);
    constexpr int limit = 768;
    std::vector<llama_token> tokens(8192 - limit);
    int count = llama_tokenize(vocab, prompt.data(), prompt.size(), tokens.data(),
                               tokens.size(), false, true);
    if (count <= 0) return 3;

    auto params = llama_context_default_params();
    params.n_ctx = count + limit;
    params.n_batch = count;
    auto *ctx = llama_init_from_model(model, params);
    if (!ctx) return 4;
    auto *sampler = llama_sampler_init_greedy();
    auto batch = llama_batch_get_one(tokens.data(), count);
    llama_token next;
    for (int i = 0; i < limit; ++i) {
        if (llama_decode(ctx, batch) != 0) return 5;
        next = llama_sampler_sample(sampler, ctx, -1);
        if (llama_vocab_is_eog(vocab, next)) break;
        char piece[512];
        int size = llama_token_to_piece(vocab, next, piece, sizeof(piece), 0, false);
        if (size < 0) return 6;
        std::cout.write(piece, size);
        batch = llama_batch_get_one(&next, 1);
    }
    llama_sampler_free(sampler);
    llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
}
