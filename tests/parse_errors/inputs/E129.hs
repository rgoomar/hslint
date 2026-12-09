{-# LANGUAGE Arrows, QualifiedDo #-}
module M where
f = proc x -> (g -< x) :: Int
