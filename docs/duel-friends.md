# A duel in enth (for friends)

A duel is one hidden sound that two people rebuild by ear, each on their own computer, and then compare. There is no server and no account: you send each other short codes over the chat you already use. It takes about 10 minutes each.

**You both need the same enth build, the one this sheet came with.** Install it first: [friends-install.md](friends-install.md) (the zip has a copy as `INSTALL.md`). Start with your volume low.

## 1. Play

One of you starts; the other gets the code.

- **If you start:** click **Recreate** at the top of the window, pick a level with the five dots (2 is a good first duel), then **Start**. enth makes a hidden sound and gives you a patch to change.
- **If your friend started:** click **Duel** in the bottom-left corner, paste their whole message into the box (Ctrl+V, or the **Paste** button), click **Read**, then **Play**. You get the same hidden sound.

Rebuild the sound by ear: **Target ▶** plays the hidden sound, **Mine ▶** plays yours, **Submit** scores it. enth says **Passed** when your sound is close enough (the score line shows the pass mark). Stop when it passes, or when you have had enough (**End**, then **End and restore my patch**). Hints are allowed; the result says how many you used. **Reveal** shows the answer and ends your side of the duel: a revealed round has no result to share.

## 2. Send your result (the scorecard)

1. Click **Duel** (bottom-left corner), then **Share result**.
2. Click **Copy message** and paste it into your chat. It looks like this:

   ```text
   enth duel · Level 2 · 1080-1000-0002-D9
   100.0 % in 2:41 · 3 submits · 0 hints
   F120-8010-0000-…
   ```

Send it as soon as you finish. It gives nothing away about your patch, and it fixes your answer: you cannot change it after seeing your friend's.

## 3. Swap answers

When **both** of you have played:

1. Click **Copy answer** and send that code too. It holds your patch, so don't send it before your friend has played.
2. Paste your friend's answer code into the box (**Paste**, or Ctrl+V and **Read**).
3. Click **Verify**.

enth now plays your friend's patch on **your** computer and scores it, next to yours. You see both results side by side. Afterwards **▶ Theirs** plays their patch, and **Use theirs** loads it into the synth so you can see how they did it (**Undo** in the header gives your own patch back).

If your friend's answer arrives before you have played, enth keeps it sealed until you have submitted or given up.

## What the words mean

- **"Checked on your computer"**: your enth rebuilt the patch from the code and scored it itself. That number does not depend on what your friend's app claimed.
- **"Reported"**: the time, the number of submits and the hints come from your friend's app as they are. enth cannot check them.
- **The honest limit:** a code proves what a patch scores. It does not prove who made the patch or how long it took. enth's own tools can solve any challenge, so duels are for friends, not for prizes.

A code holds no name, no account and no date. Your duels are kept in a file on your computer (`Documents/enth/Duels`), and nothing is sent anywhere unless you paste it into a chat yourself.

## If enth does not accept a code

| What you see | What it means | What to do |
| --- | --- | --- |
| "That code does not work: made by a newer enth: update enth to play it" | Your enth is from before duels | **Update enth** to the build this sheet came with |
| "That code does not work: a code has 14 symbols, or 35 to 44 for custom settings, hyphens not counted: part of it is missing or extra" | The same: an enth from before duels says this for longer codes (most answer codes) | **Update enth** |
| "That code does not work: codes use 0-9 and A-Z without I, L, O and U: check for a typo" after pasting a whole message into **Paste a code** | An enth from before duels reads one code at a time, and no duel codes | **Update enth**; then paste messages into the **Duel** box, not into **Paste a code** |
| There is no **Duel** button in the bottom-left corner | Your enth is from before duels | **Update enth** |
| "They play engine …; you run …" | You two have different builds. The duel still works, and enth shows both numbers | Both install the same build if the numbers differ |
| "the check symbol does not match" or "a typo" in the Duel card | A character was lost or changed on the way | Copy the whole message again; on a phone, copy the message itself rather than retyping |

Codes are plain capital letters and digits, so every chat app carries them. Case, hyphens, spaces and line breaks do not matter, and you can paste a whole message with other text around the code. An answer code can be up to about 300 characters at level 5: fine in Discord, Telegram, WhatsApp and Signal, too long for one SMS.

## If something breaks

Tell me what you clicked and what enth said, and send the code that did not work. Thank you for playing.
