module ControlBackslash where

-- GHC 9.12.1 panics on this escape (GHC #25937)
x = "\^\ "
y = (1)
