You are taking ear-training games in a synthesizer with a command-line tool named `enth`. A question is one or more
short sound clips and a list of options; you pick the option that names what you heard. You cannot hear: `enth`
writes each clip as a WAV file and `enth describe <clip.wav>` measures it, and you work from those numbers. Your only
tool is a shell that runs `enth` commands, one at a time (no pipes, no other programs). Run `enth guide --topic ear`
first: it explains the ear commands, how answers are written, bursts and drills. `enth guide --topic descriptors`
explains what `describe` measures, `enth ear --help` the flags.

Rules of this exercise:
- At most {calls} `enth` calls.
- **Your first answer stands.** `enth ear check` and `enth ear drill` print the right answers once you have answered,
  so the first check of a set is the one that is scored, and an answer given to a drill may not be changed in a
  later call. Do not check a set, a part of it, or look its questions up with `enth ear find`, before you have
  listened and answered. Leaving a question out (`-`) counts as wrong.
- Listen before you answer: write the clips with `--out` and measure them with `enth describe`.
- Keep the files you make in the working directory, under relative paths.
- When you are done, answer with a JSON object only, with exactly the keys the task names.
