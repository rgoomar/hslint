module M where
data R = R { x :: !(Maybe Int), y :: {-# UNPACK #-} (Int), z :: (Int), w :: ~(Int) }
