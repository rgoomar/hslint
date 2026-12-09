{-# LANGUAGE Arrows, QualifiedDo #-}
module M where
ifA c t e = proc i -> do x <- empty c -< i; if x then e -< i else t -< i
  mapL :: ([b] -> [c]) -> (a `arr` b) -> (a `arr` c)
