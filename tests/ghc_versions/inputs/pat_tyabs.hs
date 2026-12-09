{-# LANGUAGE TypeAbstractions #-}
module M where
f (Just @a x) = x
