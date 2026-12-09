{-# LANGUAGE TypeAbstractions #-}
module M where
f (C @t _ _ _) = 1
g (C _ _ _) = 1
