title: Lesson 2: The timeline
summary: Scrub and play, jump between keys, set the end of the range, move a key in time, and copy a key to make the cube wait.
# Setup, not recorded: the course records in one run, so the cube and its keys from lesson 1 are still here.
select Cube
wait 5
key w quiet
wait 3
rec on
hold 10
say: Alright, the timeline. This is where you control time. ^Drag along its top row to scrub back and forth, and watch the cube follow.
scrub 1 100 50
hold 6
scrub 100 40 30
hold 10
say: ^Space plays, and Space again stops.
play 60
hold 8
say: ^End jumps to the last frame,
key end
hold 10
say: and ^Home jumps back to the first.
key home
hold 10
say: The ^period key hops to the next key,
key .
hold 12
say: and ^comma hops back to the one before.
key ,
hold 12
say: This bar along the very bottom is the playback range. ^Drag its right end in to frame 120, so playback stops there.
rangeend 120
hold 15
say: Want a key to happen at a different time? Drag its mark with the middle mouse button. ^Let's slide the second key from 100 to 70, so the cube reaches the wall sooner.
slidekey 100 70
hold 15
say: Changed your mind? ^Control Z undoes it.
key ctrl+z
hold 15
say: Now ^hold Shift and middle-drag the first key to frame 20. Shift copies the key, so the cube waits before it moves.
slidekey 1 20 copy
hold 12
say: ^Back to frame 1,
key home
hold 5
say: and ^play. See? The cube sits still for 20 frames, then takes off.
play 119
hold 15
