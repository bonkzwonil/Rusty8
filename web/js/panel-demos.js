// Small programs for the lamps, written for this page. They all start at 0200.
// Each entry of `words` is a start address and the words from there on.
// LO/HI: an ISZ/JMP loop over 4096 counts takes 15 to 18 ms.
import { KEY } from './machine.js';

export const START = 0o200;

export const DEMOS = [
  {
    id: 'blinker', name: 'Blinker', sr: 0,
    text: 'The accumulator and the multiplier quotient trade a chequered pattern about three times a second.',
    words: [[0o200, [
      0o7300, //       CLA CLL
      0o1227, // LOOP, TAD COUNT
      0o3230, //       DCA HI
      0o1231, //       TAD PAT
      0o7040, //       CMA
      0o3231, //       DCA PAT
      0o1231, //       TAD PAT
      0o7421, //       MQL
      0o1231, //       TAD PAT
      0o7040, //       CMA
      0o2232, // WAIT, ISZ LO
      0o5212, //       JMP WAIT
      0o2230, //       ISZ HI
      0o5212, //       JMP WAIT
      0o7220, //       CLA CML
      0o5201, //       JMP LOOP
    ]], [0o227, [
      0o7750, // COUNT, -24
      0,      // HI
      0o5252, // PAT
      0,      // LO
    ]]],
  },
  {
    id: 'rotate', name: 'Rotating light', sr: 3,
    text: 'One lit lamp runs through link and accumulator; the four rightmost switches slow it down.',
    words: [[0o200, [
      0o7320, //       CLA CLL CML
      0o7004, // LOOP, RAL
      0o3216, //       DCA SAVE
      0o7604, //       LAS
      0o0215, //       AND K17
      0o7040, //       CMA
      0o3217, //       DCA HI
      0o1216, //       TAD SAVE
      0o2220, // WAIT, ISZ LO
      0o5210, //       JMP WAIT
      0o2217, //       ISZ HI
      0o5210, //       JMP WAIT
      0o5201, //       JMP LOOP
      0o0017, // K17
      0,      // SAVE
      0,      // HI
      0,      // LO
    ]]],
  },
  {
    id: 'wander', name: 'Deep thought', sr: 0,
    text: 'A waiting loop writes itself to a new random address again and again, so every row of lamps keeps changing its mind.',
    words: [[0o20, [
      0,      // LO
      0o0200, // address of BEGIN
      0,      // HI
    ]], [0o200, [
      0o7300, // BEGIN, CLA CLL
      0o1250, //       TAD X       X = 5 * X + C
      0o7104, //       CLL RAL
      0o7104, //       CLL RAL
      0o1250, //       TAD X
      0o1251, //       TAD C
      0o3250, //       DCA X
      0o1250, //       TAD X
      0o0252, //       AND K1770
      0o1253, //       TAD K2000
      0o3254, //       DCA PTR
      0o1254, //       TAD PTR
      0o3255, //       DCA BASE
      0o1254, //       TAD PTR
      0o0256, //       AND K177
      0o1257, //       TAD JUMP
      0o3260, //       DCA BACK    JMP to the start of the copy
      0o1261, //       TAD W0
      0o3654, //       DCA I PTR
      0o2254, //       ISZ PTR
      0o1260, //       TAD BACK
      0o3654, //       DCA I PTR
      0o2254, //       ISZ PTR
      0o1262, //       TAD W2
      0o3654, //       DCA I PTR
      0o2254, //       ISZ PTR
      0o1260, //       TAD BACK
      0o3654, //       DCA I PTR
      0o2254, //       ISZ PTR
      0o1263, //       TAD W4
      0o3654, //       DCA I PTR
      0o1250, //       TAD X       wait 1 to 8 rounds
      0o0264, //       AND K7
      0o1265, //       TAD M10
      0o3022, //       DCA HI
      0o1250, //       TAD X
      0o7012, //       RTR
      0o7421, //       MQL
      0o1250, //       TAD X
      0o5655, //       JMP I BASE
      0o1234, // X
      0o2365, // C
      0o1770, // K1770
      0o2000, // K2000
      0,      // PTR
      0,      // BASE
      0o0177, // K177
      0o5200, // JUMP
      0,      // BACK
      0o2020, // W0,   ISZ LO
      0o2022, // W2,   ISZ HI
      0o5421, // W4,   JMP I 21
      0o0007, // K7
      0o7770, // M10
    ]]],
  },
  {
    id: 'mirror', name: 'Switch mirror', sr: 0o5070,
    text: 'Copies the switch register into the accumulator, and its opposite into the multiplier quotient: flip a switch and watch.',
    words: [[0o200, [
      0o7604, // LOOP, LAS
      0o7040, //       CMA
      0o7421, //       MQL
      0o7604, //       LAS
      0o2207, // WAIT, ISZ LO
      0o5204, //       JMP WAIT
      0o5200, //       JMP LOOP
      0,      // LO
    ]]],
  },
];

/** Put a demo into memory and start it with the panel keys, as a person would. */
export function runDemo(machine, demo) {
  machine.key(KEY.stop);
  machine.reset(START);
  for (const [addr, words] of demo.words) words.forEach((w, i) => machine.poke(addr + i, w));
  machine.setSwitches({ sr: START, df: 0, if: 0 });
  machine.key(KEY.loadAdd);
  machine.key(KEY.start);
  machine.setSwitches({ sr: demo.sr });
}
