\version "2.24.4"
\header { title = "Flute and Piano" tagline = ##f }
\paper { #(set-paper-size "a5") }
\score {
  \new StaffGroup <<
    \new Staff \with { instrumentName = "Flute" } { \time 4/4 c'''1 | d'''1 | e'''1 \bar "|." }
    \new PianoStaff \with { instrumentName = "Piano" } <<
      \new Staff { c''4 d''4 e''4 f''4 | e''1 | g''1 }
      \new Staff { \clef bass c1 | c1 | c1 }
    >>
  >>
  \layout {}
}
