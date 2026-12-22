# 0038 What a person attaches is kept by the host, and named to the agent as a file
**Decision** (row 14, CT-3). A person can give pictures, long pastes and files with a message. The client sends them up in parts; the host keeps each once, by its bytes, under `attachments/` in its own folder, and says what they are in `attachments.json` beside the journal, written new and then renamed. No table: what belongs to history is `with` on the prompt's `item.started`, and the rest is housekeeping.

**What it is, its bytes say.** PNG, JPEG, GIF and WebP that say how large they are are pictures; what is UTF-8 without a zero is text; all else is a file. The name is shown and decides nothing. An SVG is text. Nothing is fetched from anywhere.

**To every program the same way.** The host puts a copy, to be read only, into the agent's own folder, in a folder whose name nobody knew before, and names it at the end of the message. That works with every harness, on every model, over a restart and when a conversation begins anew, because the words are all there is to it: what is in the journal is what the agent was told, to the letter, and the client shows chips in the place of that paragraph. A picture given in the message itself (Claude Code, ACP programs that say they take images) is better, as it needs no reading and no yes for it, and can be added beside this without changing the wire.

**Limits** are in `host.limits`: 20 with a message, a picture 10 MiB and 40 million pixels, a file 32 MiB, 80 MiB with a message, 2 GiB in all. When that is full, what nobody has said goes, the oldest first; then a new one is refused in words. What nobody has said in a day goes. What was said stays, as the journal does.

**Keys.** What begins as a private key does, or has a name that keys and password files have, is refused, with no way round it: a person who means it can put it into the folder themselves. It is a net for a slip of the hand and not a filter for secrets.

**Whose word it is.** The message is a person's; what is in a file is not, and the paragraph says that it was attached.

**Alternatives.** The path as the person's system has it: no copy, but the file may change or go, and it may be where the agent cannot read. Into the workspace: it would be in the person's changes. A table in the journal: a schema for what one small file holds. Asking about a key and then sending it (`sure`): one more question that is answered without being read.

**Trade-offs and risks.** A program that asks before it reads outside its folder asks for these too. Each message copies what goes with it once more, in the folder for what may be lost. An older client shows the paragraph as words. The names of what was attached are in the journal.

**Not built.** A picture in the message itself. Before it is: what is sent to a program is kept among its last messages, and pictures must not be; a provider refuses a request with a picture it cannot read, or with one of more than 2000 pixels a side among many, and then the whole conversation, so the host would have to know that a picture is whole and not only what it begins with; and none of it can be said to work before a real program has been given one. Pasting a picture from the clipboard: Flutter has no way to it without code for each system or a plugin. HEIC. **Look again** when a program is seen to ask for every picture.
