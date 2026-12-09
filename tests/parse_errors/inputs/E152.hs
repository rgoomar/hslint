{-# LANGUAGE Arrows, UnboxedSums #-}
module M where
f = proc x -> (# g -< x | #)
