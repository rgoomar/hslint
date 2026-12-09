{-# LANGUAGE Arrows, QualifiedDo #-}
module M where
f = proc x -> y@(g -< x)
