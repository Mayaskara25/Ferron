"""T4 training step. Keep the original four-example optimizer batch."""
def pack(batch, pad):
    width = max(len(ids) for _, ids, _ in batch)
    start = min(len(prompt) for prompt, _, _ in batch) - 1
    inputs, masks, targets = [], [], []
    for prompt, ids, _ in batch:
        padding = width - len(ids)
        inputs.append(ids + [pad] * padding)
        masks.append([1] * len(ids) + [0] * padding)
        labels = [-100] * len(prompt) + ids[len(prompt):] + [-100] * padding
        targets.append(labels[start + 1:])
    return inputs, masks, targets, width - start


def train_epoch(model, examples, opt, scaler, epoch, pad):
    import time
    import torch
    from torch.nn.functional import cross_entropy
    started = time.monotonic()
    losses = []
    for i in range(0, len(examples), 4):
        inputs, masks, targets, keep = pack(examples[i:i+4], pad)
        x, mask, y = [torch.tensor(v, device="cuda") for v in (inputs, masks, targets)]
        opt.zero_grad(set_to_none=True)
        # Project only the suffix containing supervised tokens into the large vocabulary.
        with torch.autocast("cuda", dtype=torch.float16):
            logits = model(input_ids=x, attention_mask=mask, logits_to_keep=keep,
                           use_cache=False).logits[:, -keep:-1]
            terms = cross_entropy(logits.transpose(1, 2), y, reduction="none")
            loss = (terms.sum(1) / (y != -100).sum(1)).mean()
        if not torch.isfinite(loss):
            raise RuntimeError("Non-finite training loss")
        scaler.scale(loss).backward()
        scaler.unscale_(opt)
        torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
        scaler.step(opt)
        scaler.update()
        losses.append(loss.item())
        done = i + len(inputs)
        if done == 4 or done % 100 == 0 or done == len(examples):
            eta = (time.monotonic() - started) * (len(examples) - done) / done / 60
            print(f"Epoch {epoch} | {done}/{len(examples)} | loss {sum(losses)/len(losses):.4f} | training ETA {eta:.1f} min")
    return losses
