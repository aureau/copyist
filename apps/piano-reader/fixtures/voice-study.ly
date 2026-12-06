\version "2.24.4"
\header { title = "Voice Study" tagline = ##f }
\paper { #(set-paper-size "a5") }
\score {
  \new PianoStaff <<
    \new Staff <<
      \new Voice {
        \voiceOne
        \time 4/4
        c''4 c''4 d''4 c''4 |
        <e'' g''>2 e''2~ |
        e''4 f''4 \tuplet 3/2 { g''8 a''8 b''8 } c'''4 \bar "|."
      }
      \new Voice {
        \voiceTwo
        c'2 c'2 | c'1 | c'1
      }
    >>
    \new Staff { \clef bass c1 | c1 | c1 }
  >>
  \layout {}
}
