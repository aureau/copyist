\version "2.24.4"
\header { title = "Voices With Hidden Time" tagline = ##f }
\paper { #(set-paper-size "a5") }
\score {
  \new PianoStaff <<
    \new Staff <<
      \new Voice {
        \voiceOne \time 4/4
        c''4 d''4 e''4 f''4 |
        \once \omit Stem g''4 r4 a''4 b''4 |
        c'''4 b''4 a''4 g''4 \bar "|."
      }
      \new Voice {
        \voiceTwo
        c'2 c'2 |
        s8 g'8[ a'8] s8 \once \omit Rest r8 c'8 \once \omit Rest r4 |
        c'2 c'2
      }
    >>
    \new Staff { \clef bass c1 | f1 | g1 }
  >>
  \layout {}
}
